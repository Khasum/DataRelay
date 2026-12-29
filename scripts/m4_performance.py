"""Reproducible local M4 transport baseline for all three MapObj routes.

This is a transport baseline, not a production capacity claim. It starts one
real Engine process per route, sends complete MapObj TCP frames, receives all
36 FVUss datagrams, and records p50/p99 end-to-end wall latency plus Engine CPU
seconds sampled through the host process table.
"""
from __future__ import annotations

import json
import math
import pathlib
import socket
import subprocess
import sys
import threading
import time
from datetime import datetime, timezone

ROOT = pathlib.Path(__file__).resolve().parents[1]
ENGINE = ROOT / "target" / "debug" / "datarelay-engine.exe"
CONFIG = ROOT / "config" / "m4-three-link-sanitized.json"
VECTORS = ROOT / "docs" / "mapobj-test-vectors.json"
OUTPUT = ROOT / "evidence" / "m4_performance.json"
SAMPLES = 20
WARMUP = 3


def fixture() -> bytes:
    vectors = json.loads(VECTORS.read_text(encoding="utf-8"))
    return bytes.fromhex(vectors["cases"][0]["raw_input"]["bytes_hex"])


def write_route_config(index: int) -> tuple[pathlib.Path, dict]:
    config = json.loads(CONFIG.read_text(encoding="utf-8"))
    route = config["routes"][index]
    config["inputs"] = [config["inputs"][index]]
    config["outputs"] = [config["outputs"][index]]
    config["routes"] = [route]
    path = ROOT / "evidence" / f".m4_perf_route_{index}.json"
    path.write_text(json.dumps(config), encoding="utf-8")
    return path, config


class Engine:
    def __init__(self, config: pathlib.Path):
        self.lines: list[str] = []
        self.errors: list[str] = []
        self.process = subprocess.Popen(
            [str(ENGINE), "--config", str(config)],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
            bufsize=1,
        )
        threading.Thread(target=self._drain, args=(self.process.stdout, self.lines), daemon=True).start()
        threading.Thread(target=self._drain, args=(self.process.stderr, self.errors), daemon=True).start()

    @staticmethod
    def _drain(stream, output):
        for line in stream:
            output.append(line.rstrip("\n"))

    def wait_ready(self) -> bool:
        deadline = time.time() + 8
        while time.time() < deadline:
            if "READY" in self.lines:
                return True
            if self.process.poll() is not None:
                return False
            time.sleep(0.01)
        return False

    def cpu_seconds(self) -> float | None:
        command = [
            "powershell",
            "-NoProfile",
            "-Command",
            f"$p=Get-Process -Id {self.process.pid} -ErrorAction SilentlyContinue; if ($p) {{ $p.CPU }}",
        ]
        result = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace")
        value = result.stdout.strip()
        try:
            return float(value) if value else None
        except ValueError:
            return None

    def stop(self) -> int | None:
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
        return self.process.returncode


def percentile(values: list[float], fraction: float) -> float:
    ordered = sorted(values)
    index = min(len(ordered) - 1, max(0, math.ceil(fraction * len(ordered)) - 1))
    return ordered[index]


def route_baseline(index: int, raw: bytes) -> dict:
    config_path, config = write_route_config(index)
    input_port = int(config["inputs"][0]["bind"].rsplit(":", 1)[1])
    output_host, output_port_text = config["outputs"][0]["target"].rsplit(":", 1)
    output_port = int(output_port_text)
    receiver = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    receiver.bind((output_host, output_port))
    receiver.settimeout(5)
    engine = Engine(config_path)
    ready = engine.wait_ready()
    latencies_ms: list[float] = []
    missing = 0
    cpu_before = engine.cpu_seconds()
    if ready:
        sender = socket.create_connection(("127.0.0.1", input_port), timeout=5)
        for iteration in range(WARMUP + SAMPLES):
            started = time.perf_counter_ns()
            sender.sendall(raw)
            received = 0
            deadline = time.monotonic() + 5
            while received < 36 and time.monotonic() < deadline:
                try:
                    receiver.recvfrom(2048)
                    received += 1
                except socket.timeout:
                    break
            if received != 36:
                missing += 1
            elif iteration >= WARMUP:
                latencies_ms.append((time.perf_counter_ns() - started) / 1_000_000)
        sender.close()
    cpu_after = engine.cpu_seconds()
    returncode = engine.stop()
    receiver.close()
    config_path.unlink(missing_ok=True)
    cpu_delta = None
    if cpu_before is not None and cpu_after is not None:
        cpu_delta = max(0.0, cpu_after - cpu_before)
    return {
        "route_id": config["routes"][0]["id"],
        "input": config["inputs"][0]["bind"],
        "output": config["outputs"][0]["target"],
        "ready": ready,
        "samples": len(latencies_ms),
        "warmup": WARMUP,
        "requested_samples": SAMPLES,
        "missing_frames": missing,
        "latency_ms": {
            "p50": percentile(latencies_ms, 0.50) if latencies_ms else None,
            "p99": percentile(latencies_ms, 0.99) if latencies_ms else None,
            "min": min(latencies_ms) if latencies_ms else None,
            "max": max(latencies_ms) if latencies_ms else None,
            "all": latencies_ms,
        },
        "engine_cpu_seconds": cpu_delta,
        "engine_exit_code": returncode,
        "engine_stdout_tail": engine.lines[-20:],
        "engine_stderr_tail": engine.errors[-20:],
    }


def main() -> int:
    started = datetime.now(timezone.utc).isoformat()
    routes = [route_baseline(index, fixture()) for index in range(3)]
    evidence = {
        "schema_version": 1,
        "started": started,
        "finished": datetime.now(timezone.utc).isoformat(),
        "method": "one real Engine, one TCP sender socket, and one UDP receiver socket per route; three warmup frames then twenty measured frames",
        "host": {"platform": sys.platform, "python": sys.version, "engine": str(ENGINE)},
        "routes": routes,
        "passed": all(
            route["ready"]
            and route["samples"] == SAMPLES
            and route["missing_frames"] == 0
            and route["engine_exit_code"] == 1
            for route in routes
        ),
        "interpretation": "Local Windows loopback transport baseline only. p50/p99 are end-to-end wall latency from TCP sendall through receipt of the 36th FVUss datagram. CPU is the Engine process CPU-time delta sampled from Get-Process. These measurements do not establish production throughput or a speedup multiplier.",
        "production_boundary": "Run scripts/m4_network_boundary.py on the target PC/Orin host with the site config and --execute to check interface, DNS, route, MTU probe, and TCP reachability. UDP sendto has no delivery acknowledgement, so packet capture at the peer remains required.",
    }
    OUTPUT.write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({
        "passed": evidence["passed"],
        "routes": [
            (route["route_id"], route["latency_ms"]["p50"], route["latency_ms"]["p99"], route["engine_cpu_seconds"])
            for route in routes
        ],
    }))
    return 0 if evidence["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
