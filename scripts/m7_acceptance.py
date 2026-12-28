"""Run the local M7 acceptance commands and write machine-readable evidence."""

from __future__ import annotations

import hashlib
import json
import platform
import shutil
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def run(label: str, command: list[str], cwd: Path = ROOT) -> dict[str, object]:
    started = time.monotonic()
    executable = shutil.which(command[0])
    if executable is None:
        raise RuntimeError(f"command is unavailable: {command[0]}")
    resolved = [executable, *command[1:]]
    result = subprocess.run(
        resolved,
        cwd=cwd,
        text=True,
        encoding="utf-8",
        errors="replace",
        capture_output=True,
        check=False,
    )
    return {
        "label": label,
        "command": resolved,
        "returncode": result.returncode,
        "duration_seconds": round(time.monotonic() - started, 3),
        "stdout_tail": result.stdout[-2000:],
        "stderr_tail": result.stderr[-2000:],
    }


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main() -> int:
    started = datetime.now(timezone.utc).isoformat()
    checks = [
        ("cargo_fmt_check", ["cargo", "fmt", "--all", "--", "--check"]),
        ("cargo_clippy_deny_warnings", ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]),
        ("cargo_test_workspace", ["cargo", "test", "--workspace"]),
        ("cargo_build_workspace", ["cargo", "build", "--workspace"]),
        ("studio_npm_ci", ["npm", "ci", "--prefix", "studio"]),
        ("studio_npm_test", ["npm", "test", "--prefix", "studio"]),
        ("studio_npm_typecheck", ["npm", "run", "typecheck", "--prefix", "studio"]),
        ("studio_npm_build", ["npm", "run", "build", "--prefix", "studio"]),
        ("configuration_validation", [sys.executable, "scripts/m7_validate.py"]),
    ]
    records = [run(label, command) for label, command in checks]
    failures = [record for record in records if record["returncode"] != 0]
    evidence = {
        "schema_version": 1,
        "started": started,
        "finished": datetime.now(timezone.utc).isoformat(),
        "commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "host": {"system": platform.system(), "release": platform.release(), "machine": platform.machine()},
        "checks": records,
        "verified_matrix": {"local": [platform.system()], "ci_declared": ["ubuntu-latest", "windows-latest"]},
        "unverified": [
            "GitHub-hosted Ubuntu and Windows jobs were not executed locally",
            "native Orin ARM64 build, systemd behavior, physical NIC reachability, MTU, packet loss, and production timing",
        ],
        "historical_evidence": {
            "m2": "evidence/m2_acceptance.json",
            "m3": "evidence/m3_acceptance.json",
            "m4": "evidence/m4_acceptance.json",
            "m4_commit": "d0f26e8 (includes 7a6db70 shutdown/scope fixes)",
            "m5": "phase/m5-studio@d973046 (no field evidence present on M4 base)",
            "m6_branch": "phase/m6-performance:evidence/m6_acceptance.json",
        },
        "config_sha256": {
            "thermal_demo": sha256(ROOT / "config" / "thermal-demo.json"),
            "m4_sanitized": sha256(ROOT / "config" / "m4-three-link-sanitized.json"),
            "schema": sha256(ROOT / "config" / "datarelay.schema.json"),
        },
    }
    output = ROOT / "evidence" / "m7_acceptance.json"
    output.write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {output} ({len(records) - len(failures)}/{len(records)} checks passed)")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
