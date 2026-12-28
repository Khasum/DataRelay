"""Repeatable M2 acceptance using real Engine, sender, and receiver processes."""

import copy
import json
import os
import platform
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
ENGINE = ROOT / "target" / "debug" / "datarelay-engine.exe"
SEND = ROOT / "target" / "debug" / "relay-send.exe"
RECV = ROOT / "target" / "debug" / "relay-recv.exe"
BASE = json.loads((ROOT / "config" / "thermal-demo.json").read_text(encoding="utf-8-sig"))


_used_ports = set()


def free_port(kind=socket.SOCK_STREAM):
    for _ in range(20):
        sock = socket.socket(socket.AF_INET, kind)
        try:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        except OSError:
            sock.close()
            continue
        sock.close()
        if port not in _used_ports:
            _used_ports.add(port)
            return port
    raise RuntimeError("could not select a free loopback port after retries")


def drain(proc, output):
    for line in proc.stdout:
        output.put(line.rstrip())


def wait_line(proc, lines, needle, timeout=10):
    end = time.time() + timeout
    seen = []
    while time.time() < end:
        try:
            line = lines.get(timeout=max(0.05, end - time.time()))
        except queue.Empty:
            break
        seen.append(line)
        if needle in line:
            return seen
    raise RuntimeError(f"process {proc.pid} did not report {needle}: {seen}")


def finish_process(proc, lines):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=3)
    while not lines.empty():
        proc._m2_lines.append(lines.get_nowait())
    return proc.returncode


def build_config(input_mode, input_port, output_ports, paused=None):
    cfg = copy.deepcopy(BASE)
    cfg["inputs"] = [
        {
            "id": "in1",
            "mode": input_mode,
            "bind": f"127.0.0.1:{input_port}",
            "framing": {"fixed_bytes": 3},
            "protocol": "temp-a@1",
        }
    ]
    cfg["outputs"] = []
    cfg["routes"] = []
    for index, output_port in enumerate(output_ports, 1):
        cfg["outputs"].append(
            {
                "id": f"out{index}",
                "mode": "udp_send",
                "target": f"127.0.0.1:{output_port}",
                "protocol": "meter-x@1",
            }
        )
        route = {
            "id": f"r{index}",
            "from": "in1",
            "to": f"out{index}",
            "map": copy.deepcopy(BASE["routes"][0]["map"]),
            "on_overflow": "reject_frame",
            "queue": {
                "mode": "latest-only" if index == 2 else "fifo",
                "max_frames": 1 if index == 2 else 4,
                "max_bytes": 4 if index == 2 else 64,
                "when_full": "drop_newest",
            },
        }
        if paused and index in paused:
            route["enabled"] = False
        cfg["routes"].append(route)
    return cfg


def run_case(name, cfg, sender_args, receiver_ports, expected_lines=(), receiver_count=1, sender_sequence=None):
    started = datetime.now(timezone.utc).isoformat()
    command = [str(ENGINE), "--config", "<temporary-config>"]
    receiver_procs = []
    receiver_lines = []
    engine = None
    engine_lines = queue.Queue()
    sender_result = None
    try:
        with tempfile.TemporaryDirectory(prefix=f"datarelay-{name}-") as directory:
            config_path = Path(directory) / "config.json"
            config_path.write_text(json.dumps(cfg), encoding="utf-8")
            for port in receiver_ports:
                proc = subprocess.Popen(
                    [str(RECV), "--bind", f"127.0.0.1:{port}", "--count", str(receiver_count), "--timeout-ms", "10000"],
                    cwd=ROOT,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                )
                proc._m2_lines = []
                lines = queue.Queue()
                threading.Thread(target=drain, args=(proc, lines), daemon=True).start()
                wait_line(proc, lines, "READY")
                receiver_procs.append((proc, lines))
            engine = subprocess.Popen(
                [str(ENGINE), "--config", str(config_path)],
                cwd=ROOT,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            engine._m2_lines = []
            threading.Thread(target=drain, args=(engine, engine_lines), daemon=True).start()
            wait_line(engine, engine_lines, "READY")
            commands = sender_sequence or [sender_args]
            sender_outputs = []
            for command in commands:
                sender_command = list(command)
                sender_command[0] = str(SEND)
                sender_outputs.append(subprocess.run(sender_command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace"))
            sender_result = sender_outputs[-1]
            for proc, lines in receiver_procs:
                proc.wait(timeout=12)
                receiver_lines.extend(lines.queue)
                receiver_lines.extend(proc._m2_lines)
            engine_rc = finish_process(engine, engine_lines)
            engine_output = list(engine._m2_lines)
            if expected_lines and not all(any(expected in line for line in engine_output) for expected in expected_lines):
                raise RuntimeError(f"{name}: missing expected lines {expected_lines} in {engine_output}")
            result = {
                "name": name,
                "command": command if sender_sequence is None else sender_sequence,
                "input": cfg,
                "output": {
                    "engine": engine_output,
                    "receivers": receiver_lines,
                    "sender_stdout": "\n".join(item.stdout for item in sender_outputs),
                    "sender_stderr": "\n".join(item.stderr for item in sender_outputs),
                },
                "returncode": {
                    "engine": engine_rc,
                    "sender": [item.returncode for item in sender_outputs],
                    "receivers": [proc.returncode for proc, _ in receiver_procs],
                },
                "passed": all(item.returncode == 0 for item in sender_outputs) and all(proc.returncode == 0 for proc, _ in receiver_procs),
                "started": started,
                "finished": datetime.now(timezone.utc).isoformat(),
            }
            return result
    finally:
        for proc, lines in receiver_procs:
            if proc.poll() is None:
                finish_process(proc, lines)
        if engine is not None and engine.poll() is None:
            finish_process(engine, engine_lines)
        result_time = datetime.now(timezone.utc).isoformat()
    return result


def invalid_duplicate_case():
    port = free_port()
    cfg = build_config("tcp_listen", port, [free_port()])
    second = copy.deepcopy(cfg["inputs"][0])
    second["id"] = "in2"
    cfg["inputs"].append(second)
    with tempfile.TemporaryDirectory(prefix="datarelay-duplicate-") as directory:
        path = Path(directory) / "bad.json"
        path.write_text(json.dumps(cfg), encoding="utf-8")
        result = subprocess.run(
            [str(ENGINE), "--config", str(path)],
            cwd=ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        return {
            "name": "duplicate-listener-rejected",
            "command": [str(ENGINE), "--config", str(path)],
            "input": cfg,
            "output": result.stderr or result.stdout,
            "returncode": result.returncode,
            "passed": result.returncode == 2 and "duplicate listener endpoint" in (result.stderr + result.stdout),
            "started": datetime.now(timezone.utc).isoformat(),
            "finished": datetime.now(timezone.utc).isoformat(),
        }


def run_command_case(name, command):
    started = datetime.now(timezone.utc).isoformat()
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return {
        "name": name,
        "command": command,
        "input": None,
        "output": {"stdout": result.stdout, "stderr": result.stderr},
        "returncode": result.returncode,
        "passed": result.returncode == 0,
        "started": started,
        "finished": datetime.now(timezone.utc).isoformat(),
    }


def main():
    if not all(path.exists() for path in (ENGINE, SEND, RECV)):
        raise SystemExit("run cargo build --workspace first")
    tcp = free_port()
    outputs = [free_port(socket.SOCK_DGRAM) for _ in range(3)]
    three = run_case(
        "three-routes-parallel",
        build_config("tcp_listen", tcp, outputs),
        [str(SEND), "--addr", f"127.0.0.1:{tcp}", "--chunks", "070109"],
        outputs,
    )
    tcp = free_port()
    outputs = [free_port(socket.SOCK_DGRAM) for _ in range(3)]
    paused = run_case(
        "one-paused-two-continue",
        build_config("tcp_listen", tcp, outputs, paused={2}),
        [str(SEND), "--addr", f"127.0.0.1:{tcp}", "--chunks", "070109"],
        [outputs[0], outputs[2]],
        expected_lines=('"route_id":"r2"', '"state":"paused"'),
    )
    udp = free_port(socket.SOCK_DGRAM)
    outputs = [free_port(socket.SOCK_DGRAM) for _ in range(2)]
    shared_udp = run_case(
        "shared-udp-input-two-subscriptions",
        build_config("udp_listen", udp, outputs),
        [str(SEND), "--udp", "--addr", f"127.0.0.1:{udp}", "--chunks", "070109"],
        outputs,
    )
    duplicate = invalid_duplicate_case()
    latest_fifo = run_command_case(
        "latest-only-replacement-and-fifo-limit",
        ["cargo", "test", "--workspace", "latest_only_replaces_and_fifo_bounds", "--", "--nocapture"],
    )
    tcp = free_port()
    output = free_port(socket.SOCK_DGRAM)
    residual = run_case(
        "tcp-disconnect-residual-cleanup",
        build_config("tcp_listen", tcp, [output]) ,
        [str(SEND), "--addr", f"127.0.0.1:{tcp}", "--chunks", "070109"],
        [output],
        expected_lines=("DISCONNECTED",),
        sender_sequence=[
            [str(SEND), "--addr", f"127.0.0.1:{tcp}", "--chunks", "07"],
            [str(SEND), "--addr", f"127.0.0.1:{tcp}", "--chunks", "070109"],
        ],
    )
    tcp = free_port()
    output = free_port(socket.SOCK_DGRAM)
    m1 = run_case(
        "m1-regression",
        build_config("tcp_listen", tcp, [output]),
        [str(SEND), "--addr", f"127.0.0.1:{tcp}", "--chunks", "070109|07FFDD"],
        [output],
        receiver_count=2,
    )
    check_config = run_command_case(
        "check-config-compatibility",
        [str(ENGINE), "--check-config", "config/thermal-demo.json"],
    )
    version = run_command_case("version-compatibility", [str(ENGINE), "--version"])
    evidence = {
        "suite": "DataRelay M2 acceptance",
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "environment": {"platform": platform.platform(), "python": sys.version, "cwd": str(ROOT), "loopback": "127.0.0.1 interpreted by Engine host", "engine_termination": "Engine returncode 1 in live cases is controlled termination after receiver assertions, and is recorded verbatim."},
        "cases": [three, paused, shared_udp, duplicate, latest_fifo, residual, m1, check_config, version],
        "uncovered": [
            "MapObj semantic frame-header validation, CRC, application-layer fragmentation, Clock injection, and packet-level/frame-level success split remain outside M2 runtime scope and are recorded here rather than silently treated as passing.",
            "The acceptance script exercises latest-only and FIFO through the Rust regression test because a live sender cannot deterministically outrun a local UDP worker without an artificial delay."
        ],
    }
    evidence_path = ROOT / "evidence" / "m2_acceptance.json"
    evidence_path.write_text(json.dumps(evidence, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(evidence, ensure_ascii=False, indent=2))
    if not all(case["passed"] for case in evidence["cases"]):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
