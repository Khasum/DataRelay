"""Reproducible local M2 queue and TCP-to-UDP performance baseline."""

import copy
import json
import math
import os
import queue
import socket
import subprocess
import sys
import tempfile
import threading
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BIN_SUFFIX = ".exe" if os.name == "nt" else ""
ENGINE = ROOT / "target" / "debug" / f"datarelay-engine{BIN_SUFFIX}"
BENCH = ROOT / "target" / "debug" / f"m2-bench{BIN_SUFFIX}"
BASE = json.loads((ROOT / "config" / "thermal-demo.json").read_text(encoding="utf-8-sig"))
CONTROLLED_ENGINE_CODES = {0, 1, -15, 143}


def free_port(kind):
    sock = socket.socket(socket.AF_INET, kind)
    sock.bind(("127.0.0.1", 0))
    port = sock.getsockname()[1]
    sock.close()
    return port


def read_lines(proc, output):
    for line in proc.stdout:
        output.put(line.rstrip())


def wait_line(lines, needle, timeout=10):
    end = time.perf_counter() + timeout
    seen = []
    while time.perf_counter() < end:
        try:
            line = lines.get(timeout=max(0.05, end - time.perf_counter()))
        except queue.Empty:
            break
        seen.append(line)
        if needle in line:
            return seen
    raise RuntimeError(f"missing {needle}: {seen}")


def cpu_seconds(pid):
    command = [
        "powershell",
        "-NoProfile",
        "-Command",
        f"$p=Get-Process -Id {pid} -ErrorAction SilentlyContinue; if ($p) {{ $p.CPU }}",
    ]
    try:
        value = subprocess.check_output(command, cwd=ROOT, text=True, encoding="utf-8", errors="replace").strip()
        return float(value) if value else None
    except (OSError, subprocess.SubprocessError, ValueError):
        return None


def cpu_sample_status(cpu_start, cpu_end, wall_seconds):
    """Return optional CPU metrics without changing the transport gate.

    Windows process accounting is unavailable on some hosts, including the
    hosted Ubuntu runner.  Missing samples are recorded explicitly and do not
    fail the 2,048-datagram transport baseline.  When both samples exist,
    validate the measured values so malformed accounting cannot be reported as
    a useful benchmark.
    """
    if cpu_start is None or cpu_end is None:
        return None, None, "unavailable"
    cpu_wall = cpu_end - cpu_start
    cpu_percent = cpu_wall / wall_seconds / max(1, os.cpu_count() or 1) * 100
    if (
        not math.isfinite(cpu_wall)
        or not math.isfinite(cpu_percent)
        or cpu_wall < 0
        or cpu_percent < 0
        or cpu_percent > 100
    ):
        raise RuntimeError(
            f"invalid CPU sample seconds={cpu_wall!r} percent={cpu_percent!r}"
        )
    return cpu_wall, cpu_percent, "available"


def percentile(values, quantile):
    ordered = sorted(values)
    index = round((len(ordered) - 1) * quantile)
    return ordered[index]


def main():
    samples = 2048
    started = datetime.now(timezone.utc).isoformat()
    if not ENGINE.exists() or not BENCH.exists():
        raise SystemExit("run cargo build --workspace first")
    queue_result = subprocess.run(
        [str(BENCH), "--iterations", "10000"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=True,
    )
    queue_metrics = json.loads(queue_result.stdout.strip().splitlines()[-1])
    tcp_port = free_port(socket.SOCK_STREAM)
    udp_port = free_port(socket.SOCK_DGRAM)
    cfg = copy.deepcopy(BASE)
    cfg["inputs"][0]["bind"] = f"127.0.0.1:{tcp_port}"
    cfg["outputs"][0]["target"] = f"127.0.0.1:{udp_port}"
    cfg["routes"][0]["queue"] = {
        "mode": "fifo",
        "max_frames": 256,
        "max_bytes": 4096,
        "when_full": "drop_newest",
    }
    with tempfile.TemporaryDirectory(prefix="datarelay-performance-") as directory:
        config_path = Path(directory) / "config.json"
        config_path.write_text(json.dumps(cfg), encoding="utf-8")
        udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        udp.bind(("127.0.0.1", udp_port))
        udp.settimeout(10)
        engine = subprocess.Popen(
            [str(ENGINE), "--config", str(config_path)],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        lines = queue.Queue()
        threading.Thread(target=read_lines, args=(engine, lines), daemon=True).start()
        wait_line(lines, "READY")
        cpu_start = cpu_seconds(engine.pid)
        send_times = {}
        received = {}
        receiver_error = None

        def receive():
            nonlocal receiver_error
            try:
                while sum(len(values) for values in received.values()) < samples:
                    data, _ = udp.recvfrom(64 * 1024)
                    received.setdefault(data[0], []).append((time.perf_counter_ns(), data.hex(" ").upper()))
            except (OSError, socket.timeout) as error:
                receiver_error = str(error)

        receiver = threading.Thread(target=receive, daemon=True)
        receiver.start()
        tcp = socket.create_connection(("127.0.0.1", tcp_port), timeout=5)
        wall_start = time.perf_counter()
        for index in range(samples):
            frame = bytes((index & 0xff, 0, 1))
            send_times.setdefault(index & 0xff, []).append(time.perf_counter_ns())
            tcp.sendall(frame)
        tcp.shutdown(socket.SHUT_WR)
        tcp.close()
        receiver.join(timeout=12)
        wall_seconds = time.perf_counter() - wall_start
        cpu_end = cpu_seconds(engine.pid)
        udp.close()
        engine.terminate()
        try:
            engine.wait(timeout=3)
        except subprocess.TimeoutExpired:
            engine.kill()
            engine.wait(timeout=3)
        engine_lines = []
        while not lines.empty():
            engine_lines.append(lines.get_nowait())

    received_count = sum(len(values) for values in received.values())
    if received_count != samples:
        raise RuntimeError(f"received {received_count}/{samples} datagrams: {receiver_error}")
    latencies_ms = []
    for index, sent_values in send_times.items():
        latencies_ms.extend(
            (received[index][offset][0] - sent_values[offset]) / 1_000_000
            for offset in range(len(sent_values))
        )
    cpu_wall, cpu_percent, cpu_sampling = cpu_sample_status(cpu_start, cpu_end, wall_seconds)
    result = {
        "name": "m2-performance-baseline",
        "command": [str(BENCH), "--iterations", "10000", str(ENGINE), "--config", "<temporary-config>"],
        "started": started,
        "finished": datetime.now(timezone.utc).isoformat(),
        "environment": {"platform": sys.platform, "python": sys.version, "cpu_count": os.cpu_count()},
        "frame_queue": queue_metrics,
        "dispatch_socket": {
            "samples": samples,
            "latency_p50_ms": percentile(latencies_ms, 0.50),
            "latency_p99_ms": percentile(latencies_ms, 0.99),
            "throughput_frames_per_sec": samples / wall_seconds,
            "cpu_seconds": cpu_wall,
            "cpu_percent_of_machine": cpu_percent,
            "cpu_sampling": cpu_sampling,
            "received_datagrams": received_count,
            "engine_returncode": engine.returncode,
            "engine_lines": len(engine_lines),
        },
        "bottleneck": "End-to-end latency includes TCP send, Engine frame dispatch, FrameQueue, UDP send, and local receive. STATUS JSON plus stdout flush is intentionally present in this M2 baseline and is a measurable serialization/flush cost. CPU sampling uses Get-Process and is null when Windows process accounting is unavailable.",
        "passed": received_count == samples and engine.returncode in CONTROLLED_ENGINE_CODES,
    }
    path = ROOT / "evidence" / "m2_performance.json"
    path.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, indent=2))
    if not result["passed"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
