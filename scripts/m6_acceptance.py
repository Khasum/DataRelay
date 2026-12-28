"""Run the M6 Windows benchmark and write reproducible acceptance evidence."""

from __future__ import annotations

import hashlib
import json
import platform
import subprocess
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE_JSON = ROOT / "evidence" / "m6_acceptance.json"
EVIDENCE_MD = ROOT / "evidence" / "m6_review.md"


def run(command: list[str]) -> dict:
    try:
        result = subprocess.run(
            command,
            cwd=ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=1_800,
        )
        return {
            "command": command,
            "returncode": result.returncode,
            "stdout_tail": result.stdout[-8_000:],
            "stderr_tail": result.stderr[-8_000:],
        }
    except (OSError, subprocess.TimeoutExpired) as error:
        return {
            "command": command,
            "returncode": 1,
            "stdout_tail": "",
            "stderr_tail": f"{type(error).__name__}: {error}",
        }


def parse_benchmark(result: dict) -> dict:
    output = f"{result['stdout_tail']}\n{result['stderr_tail']}"
    candidates = [line.strip() for line in output.splitlines() if line.strip().startswith("{")]
    if not candidates:
        return {"parse_error": "m6_benchmark emitted no JSON", "passed": False}
    try:
        parsed = json.loads(candidates[-1])
    except json.JSONDecodeError as error:
        return {"parse_error": f"invalid m6_benchmark JSON: {error}", "passed": False}
    if not isinstance(parsed, dict):
        return {"parse_error": "m6_benchmark JSON root was not an object", "passed": False}
    return parsed


def main() -> int:
    started = datetime.now(timezone.utc).isoformat()
    head = subprocess.run(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=False
    ).stdout.strip()
    commands = [
        ["cargo", "fmt", "--all", "--", "--check"],
        ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
        ["cargo", "test", "--workspace"],
        ["cargo", "build", "--workspace", "--release"],
        ["wsl", "bash", "-lc", "rustc --version && cargo --version"],
        ["cargo", "run", "--quiet", "--release", "-p", "datarelay-tools", "--bin", "m6_benchmark"],
    ]
    results = [run(command) for command in commands]
    benchmark = parse_benchmark(results[-1])
    wsl = results[-2]
    wsl_gap = None
    if wsl["returncode"] != 0:
        wsl_gap = (
            "WSL2 Rust toolchain was unavailable. The exact probe was "
            "`wsl bash -lc 'rustc --version && cargo --version'`, and its output is recorded above."
        )
    command_passed = all(item["returncode"] == 0 for item in results[:-2]) and results[-1]["returncode"] == 0
    benchmark_passed = benchmark.get("passed") is True
    evidence = {
        "schema_version": 1,
        "started": started,
        "finished": datetime.now(timezone.utc).isoformat(),
        "branch": "phase/m6-performance",
        "branch_base": "origin/phase/m3-mapobj-adapter@d973046",
        "head": head,
        "platform": {
            "system": platform.system(),
            "release": platform.release(),
            "machine": platform.machine(),
            "python": platform.python_version(),
        },
        "commands": results,
        "benchmark": benchmark,
        "passed": command_passed and benchmark_passed,
        "scope": [
            "Independent tools/src/bin/m6_benchmark.rs only calls existing M2 transform and M3 MapObj APIs.",
            "No Engine or M3 semantic source was changed.",
            "The timed inputs are deterministic, with explicit frame counts, three routes, 60 Hz reference frequency, and fixed payload sizes.",
        ],
        "bottlenecks_and_order": [
            "Fastest first improvement is to remove per-fragment allocation and packet-header/CRC construction in the M3 packetizer path.",
            "Next is batching or reusing fixed output buffers while preserving route-local counters and latest-only ownership.",
            "Then profile Tokio FrameQueue lock/wakeup contention in a socket-backed run. The current M2 timing intentionally excludes that lock path.",
            "stdout flush remains a boundary cost in relay-send because it flushes each chunk. The benchmark emits one JSON line after timing, so stdout flush is excluded from measured throughput.",
        ],
        "uncovered": [
            "No external site network, MTU, packet loss, peer ACK, or wire-level pacing.",
            "No real UDP socket in the timed M3 helper benchmark.",
        ],
    }
    if wsl_gap:
        evidence.setdefault("uncovered", []).append(wsl_gap)
    EVIDENCE_JSON.write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    benchmark_sha = hashlib.sha256(json.dumps(benchmark, sort_keys=True).encode()).hexdigest()
    EVIDENCE_MD.write_text(
        "# M6 performance and fault-injection review\n\n"
        "## Reproducibility\n\n"
        "`scripts/m6_acceptance.py` was run on Windows x86-64 from `phase/m6-performance`, based on `origin/phase/m3-mapobj-adapter@d973046`. It runs formatting, clippy, the workspace tests, a release build, a WSL2 Rust probe, and the release `m6_benchmark` command. The benchmark fixes the frame counts, three routes, 60 Hz reference frequency, M2 16-byte payload, M3 49,164-byte payload, and 1,400-byte fragments. The benchmark JSON fingerprint is `" + benchmark_sha + "`.\n\n"
        "## Measurements\n\n"
        "The evidence records throughput, frame-operation p50/p99/max latency, process CPU time/utilization, and working-set start/end/delta for M2 generic mapping and the M3 decode/conversion/route-local helper/packetizer path. M2 measures one input frame across all three routes. M3 measures one input frame across all three routes and counts all generated fragments. CPU and working set come from Windows process APIs. The M2 run uses a longer fixed sample count so Windows process-time granularity is visible.\n\n"
        "## Fault injection\n\n"
        "The harness automatically checks a slow consumer with latest-only replacement, injected send failure, interruption at fragment six, duplicate listener-port rejection through existing validation, and exit/rebind after dropping a local listener. Each case is reported with its observed callback count, counter state, and pass flag. A nonzero benchmark or failed case makes the script write `passed: false` and return nonzero.\n\n"
        "## Interpretation and limits\n\n"
        "This is an isolated API benchmark. It does not claim end-to-end socket performance or 100x improvement. M2 timing excludes Tokio FrameQueue locking/wakeup and stdout flush. M3 timing excludes a real UDP socket but includes decode, conversion, route-local latest-only helper, packetization, and the send callback. The fastest improvement order is buffer reuse and reduced per-fragment allocation, then batching while retaining route-local ownership, then profiling queue lock/wakeup contention. `relay-send` flushes each chunk, while this harness prints one JSON line after the timed regions. External-site networking, MTU/loss/ACK/pacing, and any unavailable WSL2 Rust toolchain remain explicit gaps.\n",
        encoding="utf-8",
    )
    return 0 if evidence["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
