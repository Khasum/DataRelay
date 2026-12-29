"""Repeatable M2 acceptance using real Engine, sender, and receiver processes."""

import copy
import json
import math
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
BIN_SUFFIX = ".exe" if os.name == "nt" else ""
ENGINE = ROOT / "target" / "debug" / f"datarelay-engine{BIN_SUFFIX}"
SEND = ROOT / "target" / "debug" / f"relay-send{BIN_SUFFIX}"
RECV = ROOT / "target" / "debug" / f"relay-recv{BIN_SUFFIX}"
BASE = json.loads((ROOT / "config" / "thermal-demo.json").read_text(encoding="utf-8-sig"))
CONTROLLED_ENGINE_CODES = {0, 1, -15, 143}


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


def build_config(input_mode, input_port, output_ports, paused=None, connection_policy="parallel"):
    cfg = copy.deepcopy(BASE)
    cfg["inputs"] = [
        {
            "id": "in1",
            "mode": input_mode,
            "bind": f"127.0.0.1:{input_port}",
            "framing": {"fixed_bytes": 3},
            "protocol": "temp-a@1",
            "connection_policy": connection_policy,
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


def run_case(name, cfg, sender_args, receiver_ports, expected_lines=(), receiver_count=1, sender_sequence=None, engine_extra=(), expected_hexes=None):
    started = datetime.now(timezone.utc).isoformat()
    engine_command = [str(ENGINE), "--config", "<temporary-config>", *engine_extra]
    receiver_procs = []
    receiver_lines = []
    receiver_outputs = []
    engine = None
    engine_lines = queue.Queue()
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
                [str(ENGINE), "--config", str(config_path), *engine_extra],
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
            engine_alive_before_send = engine.poll() is None
            commands = sender_sequence or [sender_args]
            sender_outputs = []
            for sender_command in commands:
                sender_command = list(sender_command)
                sender_command[0] = str(SEND)
                sender_outputs.append(subprocess.run(sender_command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace"))
            for proc, lines in receiver_procs:
                proc.wait(timeout=12)
                output = list(lines.queue) + list(proc._m2_lines)
                receiver_outputs.append(output)
                receiver_lines.extend(output)
            engine_exited_before_cleanup = engine.poll() is not None
            if engine_exited_before_cleanup:
                engine_rc = engine.returncode
                termination_reason = "engine_exited_before_cleanup"
                while not engine_lines.empty():
                    engine._m2_lines.append(engine_lines.get_nowait())
            else:
                engine_rc = finish_process(engine, engine_lines)
                termination_reason = "acceptance_cleanup"
            engine_output = list(engine._m2_lines)
            engine_error = any(
                line.startswith("engine stopped:") or " loop stopped:" in line
                for line in engine_output
            )
            receiver_byte_match = True
            if expected_hexes is not None:
                for index, output in enumerate(receiver_outputs):
                    received_hexes = [line.split(" hex=", 1)[1] for line in output if " hex=" in line]
                    if received_hexes != expected_hexes[index]:
                        receiver_byte_match = False
            if expected_lines and not all(any(expected in line for line in engine_output) for expected in expected_lines):
                raise RuntimeError(f"{name}: missing expected lines {expected_lines} in {engine_output}")
            result = {
                "name": name,
                "command": {"engine": engine_command, "senders": commands},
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
                "lifecycle": {"engine": "stop via terminate, join via wait, socket released on process exit", "receivers": "join via wait"},
                "termination_reason": termination_reason,
                "engine_alive_before_send": engine_alive_before_send,
                "engine_error": engine_error,
                "receiver_byte_match": receiver_byte_match,
                "passed": termination_reason == "acceptance_cleanup" and engine_rc in CONTROLLED_ENGINE_CODES and engine_alive_before_send and not engine_error and all(item.returncode == 0 for item in sender_outputs) and all(proc.returncode == 0 for proc, _ in receiver_procs) and receiver_byte_match,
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


def bind_failure_rebind_case():
    started = datetime.now(timezone.utc).isoformat()
    tcp = free_port()
    cfg = build_config("tcp_listen", tcp, [free_port()])
    first = None
    third = None
    first_lines = queue.Queue()
    third_lines = queue.Queue()
    with tempfile.TemporaryDirectory(prefix="datarelay-bind-rebind-") as directory:
        path = Path(directory) / "config.json"
        path.write_text(json.dumps(cfg), encoding="utf-8")
        first = subprocess.Popen([str(ENGINE), "--config", str(path)], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
        first._m2_lines = []
        threading.Thread(target=drain, args=(first, first_lines), daemon=True).start()
        wait_line(first, first_lines, "READY")
        second = subprocess.Popen([str(ENGINE), "--config", str(path)], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
        second_output, _ = second.communicate(timeout=5)
        first_rc = finish_process(first, first_lines)
        third = subprocess.Popen([str(ENGINE), "--config", str(path)], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
        third._m2_lines = []
        threading.Thread(target=drain, args=(third, third_lines), daemon=True).start()
        third_ready = wait_line(third, third_lines, "READY")
        third_rc = finish_process(third, third_lines)
        first_output = list(first._m2_lines)
        third_output = list(third._m2_lines)
        return {
            "name": "os-bind-failure-and-rebind",
            "command": [str(ENGINE), "--config", str(path)],
            "input": cfg,
            "output": {"first": first_output, "second": second_output, "third": third_output},
            "returncode": {"first": first_rc, "second": second.returncode, "third": third_rc},
            "termination_reason": {"first": "acceptance_cleanup", "second": "startup_bind_failure", "third": "acceptance_cleanup"},
            "lifecycle": "first and third stop via terminate then join via wait; second exits on bind failure; listeners are dropped before rebind",
            "passed": second.returncode == 1 and any("engine stopped:" in line for line in second_output.splitlines()) and any("READY" in line for line in third_ready),
            "started": started,
            "finished": datetime.now(timezone.utc).isoformat(),
        }


def single_active_tcp_case():
    started = datetime.now(timezone.utc).isoformat()
    tcp = free_port()
    output_port = free_port(socket.SOCK_DGRAM)
    cfg = build_config("tcp_listen", tcp, [output_port], connection_policy="single-active")
    receiver = None
    engine = None
    receiver_lines = queue.Queue()
    engine_lines = queue.Queue()
    client_code = (
        "import socket,time; s=socket.create_connection(('127.0.0.1',%d)); "
        "s.sendall(bytes.fromhex('070109')); time.sleep(1.0); s.close()" % tcp
    )
    with tempfile.TemporaryDirectory(prefix="datarelay-single-active-") as directory:
        path = Path(directory) / "config.json"
        path.write_text(json.dumps(cfg), encoding="utf-8")
        receiver = subprocess.Popen(
            [str(RECV), "--bind", f"127.0.0.1:{output_port}", "--count", "1", "--timeout-ms", "10000"],
            cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace"
        )
        receiver._m2_lines = []
        threading.Thread(target=drain, args=(receiver, receiver_lines), daemon=True).start()
        wait_line(receiver, receiver_lines, "READY")
        engine = subprocess.Popen(
            [str(ENGINE), "--config", str(path)],
            cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace"
        )
        engine._m2_lines = []
        threading.Thread(target=drain, args=(engine, engine_lines), daemon=True).start()
        wait_line(engine, engine_lines, "READY")
        first = subprocess.Popen([sys.executable, "-c", client_code], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        wait_line(engine, engine_lines, "CONNECTED")
        second = subprocess.Popen([sys.executable, "-c", client_code], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        first.wait(timeout=4)
        second.wait(timeout=4)
        receiver.wait(timeout=12)
        receiver_output = list(receiver_lines.queue) + list(receiver._m2_lines)
        engine_rc = finish_process(engine, engine_lines)
        engine_output = list(engine._m2_lines)
        received_hexes = [line.split(" hex=", 1)[1] for line in receiver_output if " hex=" in line]
        return {
            "name": "single-active-tcp",
            "command": {"engine": [str(ENGINE), "--config", str(path)], "clients": [client_code, client_code]},
            "input": cfg,
            "output": {"engine": engine_output, "receiver": receiver_output},
            "returncode": {"engine": engine_rc, "receiver": receiver.returncode, "clients": [first.returncode, second.returncode]},
            "termination_reason": "acceptance_cleanup",
            "lifecycle": "both clients joined, receiver joined, Engine stopped and joined",
            "receiver_byte_match": received_hexes == ["07 00 5A 0A"],
            "passed": engine_rc in CONTROLLED_ENGINE_CODES and receiver.returncode == 0 and first.returncode == 0 and second.returncode == 0 and any("CONNECTION_REJECTED" in line for line in engine_output) and received_hexes == ["07 00 5A 0A"],
            "started": started,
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


def optional_cpu_metrics_are_valid(performance):
    """Accept missing host CPU accounting while checking numeric samples."""
    dispatch = (performance or {}).get("dispatch_socket", {})
    cpu_seconds = dispatch.get("cpu_seconds")
    cpu_percent = dispatch.get("cpu_percent_of_machine")
    status = dispatch.get("cpu_sampling")
    if cpu_seconds is None or cpu_percent is None:
        return cpu_seconds is None and cpu_percent is None and status == "unavailable"
    return (
        status == "available"
        and math.isfinite(cpu_seconds)
        and math.isfinite(cpu_percent)
        and cpu_seconds >= 0
        and 0 <= cpu_percent <= 100
    )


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
        expected_hexes=[["07 00 5A 0A"]] * 3,
    )
    tcp = free_port()
    outputs = [free_port(socket.SOCK_DGRAM) for _ in range(3)]
    paused = run_case(
        "one-paused-two-continue",
        build_config("tcp_listen", tcp, outputs),
        [str(SEND), "--addr", f"127.0.0.1:{tcp}", "--chunks", "070109"],
        [outputs[0], outputs[2]],
        expected_lines=('"route_id":"r2"', '"state":"paused"'),
        engine_extra=("--pause", "r2"),
        expected_hexes=[["07 00 5A 0A"], ["07 00 5A 0A"]],
    )
    udp = free_port(socket.SOCK_DGRAM)
    outputs = [free_port(socket.SOCK_DGRAM) for _ in range(2)]
    shared_udp = run_case(
        "shared-udp-input-two-subscriptions",
        build_config("udp_listen", udp, outputs),
        [str(SEND), "--udp", "--addr", f"127.0.0.1:{udp}", "--chunks", "070109"],
        outputs,
        expected_hexes=[["07 00 5A 0A"], ["07 00 5A 0A"]],
    )
    duplicate = invalid_duplicate_case()
    bind_rebind = bind_failure_rebind_case()
    single_active = single_active_tcp_case()
    latest_fifo = run_command_case(
        "latest-only-replacement-and-fifo-limit",
        ["cargo", "test", "--workspace", "latest_only_", "--", "--nocapture"],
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
        expected_hexes=[["07 00 5A 0A"]],
    )
    tcp = free_port()
    output = free_port(socket.SOCK_DGRAM)
    m1 = run_case(
        "m1-regression",
        build_config("tcp_listen", tcp, [output]),
        [str(SEND), "--addr", f"127.0.0.1:{tcp}", "--chunks", "070109|07FFDD"],
        [output],
        receiver_count=2,
        expected_hexes=[["07 00 5A 0A", "07 00 A2 FE"]],
    )
    check_config = run_command_case(
        "check-config-compatibility",
        [str(ENGINE), "--check-config", "config/thermal-demo.json"],
    )
    version = run_command_case("version-compatibility", [str(ENGINE), "--version"])
    performance_case = run_command_case("m2-performance-baseline", [sys.executable, "scripts/m2_performance.py"])
    performance_metrics = None
    performance_path = ROOT / "evidence" / "m2_performance.json"
    if performance_path.exists():
        performance_metrics = json.loads(performance_path.read_text(encoding="utf-8"))
    performance_cpu_ok = optional_cpu_metrics_are_valid(performance_metrics)
    performance_case["cpu_sampling_optional"] = performance_cpu_ok
    performance_case["passed"] = performance_case["passed"] and performance_cpu_ok
    evidence = {
        "suite": "DataRelay M2 acceptance",
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "environment": {"platform": platform.platform(), "python": sys.version, "cwd": str(ROOT), "loopback": "127.0.0.1 interpreted by Engine host", "engine_termination": "Live cases record controlled termination verbatim. Windows uses code 1, POSIX runners usually use -15 for SIGTERM, and 143 is accepted for shell-mediated SIGTERM."},
        "cases": [three, paused, shared_udp, duplicate, bind_rebind, single_active, latest_fifo, residual, m1, check_config, version, performance_case],
        "performance": performance_metrics,
        "uncovered": [
            "MapObj semantic frame-header validation, CRC, application-layer fragmentation, Clock injection, packet-level/frame-level success split, target filtering, quantity limits, and zero-fill remain outside M2 runtime scope and are recorded here rather than silently treated as passing.",
            "backpressure is intentionally rejected by validate_config because M2 implements drop_newest only.",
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
