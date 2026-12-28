"""Validate the checked-in M7 examples through the real engine binary.

This deliberately invokes the release binary and asserts failure for an
unknown field. A successful JSON parse alone would allow a broken schema
boundary to pass unnoticed.
"""

from __future__ import annotations

import copy
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def engine_path() -> Path:
    name = "datarelay-engine.exe" if os.name == "nt" else "datarelay-engine"
    path = ROOT / "target" / "debug" / name
    if not path.exists():
        raise RuntimeError(f"built engine is missing: {path}")
    return path


def check_config(binary: Path, config: Path, expected_success: bool) -> str:
    result = subprocess.run(
        [str(binary), "--check-config", str(config)],
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=False,
    )
    success = result.returncode == 0
    if success != expected_success:
        raise AssertionError(
            f"unexpected --check-config result for {config}: "
            f"returncode={result.returncode}, stdout={result.stdout!r}, stderr={result.stderr!r}"
        )
    return result.stdout + result.stderr


def main() -> int:
    binary = engine_path()
    examples = [ROOT / "config" / "thermal-demo.json", ROOT / "config" / "m4-three-link-sanitized.json"]
    for example in examples:
        check_config(binary, example, True)

    # serde(deny_unknown_fields) is part of the runtime contract. Keep a
    # regression check here so a future schema relaxation cannot become a
    # silent acceptance bug.
    source = json.loads(examples[0].read_text(encoding="utf-8"))
    invalid = copy.deepcopy(source)
    invalid["__m7_unknown_field"] = True
    with tempfile.NamedTemporaryFile("w", suffix=".json", encoding="utf-8", delete=False) as handle:
        json.dump(invalid, handle)
        invalid_path = Path(handle.name)
    try:
        output = check_config(binary, invalid_path, False)
        if "unknown field" not in output:
            raise AssertionError(f"unknown-field rejection did not explain the boundary: {output!r}")
    finally:
        invalid_path.unlink(missing_ok=True)

    schema = ROOT / "config" / "datarelay.schema.json"
    parsed_schema = json.loads(schema.read_text(encoding="utf-8"))
    if parsed_schema.get("$schema") != "https://json-schema.org/draft/2020-12/schema":
        raise AssertionError("configuration schema must declare JSON Schema 2020-12")
    if parsed_schema["properties"]["schema_version"].get("const") != 1:
        raise AssertionError("configuration schema must pin schema_version to 1")
    print(f"M7_CONFIG_VALIDATED examples={len(examples)} unknown_field_rejected=true")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError, RuntimeError, json.JSONDecodeError) as error:
        print(f"m7 validation failed: {error}", file=sys.stderr)
        raise SystemExit(1)
