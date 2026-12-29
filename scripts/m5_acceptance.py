"""Run the reproducible M5 Studio checks and record bundle evidence.

The script owns icon regeneration, frontend checks, Rust checks, MSI packaging,
and artifact hashing. It deliberately records the commands and hashes that ran
instead of relying on hand-written acceptance claims.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
STUDIO = ROOT / "studio"
ICON = STUDIO / "src-tauri" / "icons" / "icon.ico"
MSI = STUDIO / "src-tauri" / "target" / "release" / "bundle" / "msi" / "DataRelay Studio_0.1.0_x64_en-US.msi"


def run(command: list[str], cwd: Path, records: list[dict[str, Any]]) -> None:
    printable = subprocess.list2cmdline(command)
    print(f"$ ({cwd.relative_to(ROOT) or '.'}) {printable}")
    executable = shutil.which(command[0]) or command[0]
    result = subprocess.run([executable, *command[1:]], cwd=cwd, text=True, encoding="utf-8", errors="replace", capture_output=True)
    if result.stdout:
        print(result.stdout, end="")
    if result.stderr:
        print(result.stderr, end="", file=sys.stderr)
    records.append({
        "command": printable,
        "cwd": str(cwd.relative_to(ROOT) or Path('.')),
        "exit_code": result.returncode,
    })
    if result.returncode:
        raise SystemExit(result.returncode)


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest().upper()


def current_branch() -> str:
    if os.environ.get("GITHUB_REF_NAME"):
        return os.environ["GITHUB_REF_NAME"]
    result = subprocess.run([shutil.which("git") or "git", "branch", "--show-current"], cwd=ROOT, text=True, capture_output=True, check=True)
    return result.stdout.strip() or "detached"


def main() -> int:
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
        sys.stderr.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skip-msi", action="store_true", help="run checks and icon verification without packaging an MSI")
    args = parser.parse_args()
    records: list[dict[str, Any]] = []
    started = datetime.now(timezone.utc).isoformat()

    before_icon = ICON.read_bytes() if ICON.exists() else None
    run([sys.executable, str(STUDIO / "scripts" / "generate_icon.py")], ROOT, records)
    first_icon = ICON.read_bytes()
    run([sys.executable, str(STUDIO / "scripts" / "generate_icon.py")], ROOT, records)
    second_icon = ICON.read_bytes()
    if first_icon != second_icon:
        raise SystemExit("icon generator is not deterministic")
    icon_record = {"path": str(ICON.relative_to(ROOT)), "bytes": len(second_icon), "sha256": sha256(ICON), "deterministic": True}
    if before_icon is not None and before_icon != first_icon:
        print("icon changed to the reproducible generated asset")

    for command in (
        ["npm", "test", "--", "--run"],
        ["npm", "run", "typecheck"],
        ["npm", "run", "build"],
        ["npm", "run", "lint"],
    ):
        run(command, STUDIO, records)
    for command in (
        ["cargo", "fmt", "--all", "--", "--check"],
        ["cargo", "fmt", "--manifest-path", "studio/src-tauri/Cargo.toml", "--", "--check"],
        ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
        ["cargo", "clippy", "--manifest-path", "studio/src-tauri/Cargo.toml", "--all-targets", "--", "-D", "warnings"],
        ["cargo", "test", "--workspace"],
        ["cargo", "test", "--manifest-path", "studio/src-tauri/Cargo.toml"],
        ["cargo", "build", "--workspace"],
        ["cargo", "build", "--manifest-path", "studio/src-tauri/Cargo.toml"],
    ):
        run(command, ROOT, records)

    msi_record: dict[str, Any] | None = None
    if not args.skip_msi:
        run(["npm", "run", "tauri", "build", "--", "--bundles", "msi"], STUDIO, records)
        if not MSI.exists() or MSI.stat().st_size == 0:
            raise SystemExit(f"MSI artifact missing or empty: {MSI}")
        msi_record = {"path": str(MSI.relative_to(ROOT)), "bytes": MSI.stat().st_size, "sha256": sha256(MSI)}
        print(f"MSI SHA-256 {msi_record['sha256']} ({msi_record['bytes']} bytes)")

    run(["git", "diff", "--check"], ROOT, records)

    evidence = {
        "milestone": "M5 Studio",
        "branch": current_branch(),
        "started": started,
        "finished": datetime.now(timezone.utc).isoformat(),
        "icon": icon_record,
        "msi": msi_record,
        "commands": records,
        "limitations": [
            "MSI acceptance verifies deterministic packaging and a non-empty artifact hash; installer execution and WebView2 launch remain outside this headless check.",
            "Linux packaging and Orin/ARM runtime remain untested on this Windows job.",
        ],
    }
    output = ROOT / "evidence" / "m5_acceptance.json"
    output.write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    print(f"wrote {output} ({len(records)} commands)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
