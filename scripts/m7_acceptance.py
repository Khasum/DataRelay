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


def file_integrity(path: Path) -> dict[str, object]:
    """Return content hashes without text conversion or newline rewriting."""
    data = path.read_bytes()
    sha256 = hashlib.sha256(data).hexdigest()
    expected_blob = hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest()
    git_blob = subprocess.check_output(
        ["git", "hash-object", "--no-filters", "--", str(path)],
        cwd=ROOT,
        text=True,
    ).strip()
    if git_blob != expected_blob:
        raise AssertionError(f"git blob hash mismatch for {path}: {git_blob} != {expected_blob}")
    return {"sha256": sha256, "git_blob_sha1": git_blob, "bytes": len(data)}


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
            "environment_validation": "phase/environment-validation@4fe7958",
            "orin_native": "evidence/orin-native-engine-10gbe.json",
            "orin_physical": "evidence/orin-physical-validation.json",
        },
        "environment_validation": {
            "validated_by": "scripts/m7_validate.py",
            "native_orin_engine_frames": 200,
            "physical_link_frames": 200,
            "physical_link_engine": "Windows Engine with external Orin Python sender/receiver",
            "tauri_native": False,
            "raw_artifacts_checked": True,
        },
        "config_integrity": {
            "thermal_demo": file_integrity(ROOT / "config" / "thermal-demo.json"),
            "m4_sanitized": file_integrity(ROOT / "config" / "m4-three-link-sanitized.json"),
            "schema": file_integrity(ROOT / "config" / "datarelay.schema.json"),
        },
        "passed": not failures,
    }
    output = ROOT / "evidence" / "m7_acceptance.json"
    output.write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    if failures:
        labels = ", ".join(str(record["label"]) for record in failures)
        print(f"M7 acceptance failed: {labels}", file=sys.stderr)
        return 1
    print(f"wrote {output} ({len(records)}/{len(records)} checks passed)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
