"""Check the shared JSON Schema and the Rust runtime semantic layer.

The structural validator below is a small dependency-free interpreter for the
keywords used by ``config/datarelay.schema.json``. It reads the checked-in
schema instead of duplicating its field rules. Runtime cases then invoke the
actual engine for cross-field and deployment semantics that JSON Schema does
not express.
"""

from __future__ import annotations

import copy
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]


def engine_path() -> Path:
    name = "datarelay-engine.exe" if os.name == "nt" else "datarelay-engine"
    path = ROOT / "target" / "debug" / name
    if not path.exists():
        raise RuntimeError(f"built engine is missing: {path}")
    return path


def check_config(binary: Path, config: Path, expected_success: bool) -> str:
    result = subprocess.run(
        [str(binary), "--check-config", str(config)], cwd=ROOT, text=True,
        encoding="utf-8", errors="replace", capture_output=True, check=False,
    )
    success = result.returncode == 0
    if success != expected_success:
        raise AssertionError(
            f"unexpected --check-config result for {config}: returncode={result.returncode}, "
            f"stdout={result.stdout!r}, stderr={result.stderr!r}"
        )
    return result.stdout + result.stderr


def resolve_ref(root: dict[str, Any], reference: str) -> dict[str, Any]:
    if not reference.startswith("#/"):
        raise AssertionError(f"unsupported schema reference {reference}")
    value: Any = root
    for part in reference[2:].split("/"):
        value = value[part.replace("~1", "/").replace("~0", "~")]
    return value


def schema_errors(instance: Any, node: dict[str, Any], root: dict[str, Any], path: str = "$") -> list[str]:
    """Interpret the structural keywords used by the shared schema."""
    errors: list[str] = []
    if "$ref" in node:
        errors.extend(schema_errors(instance, resolve_ref(root, node["$ref"]), root, path))
    for child in node.get("allOf", []):
        errors.extend(schema_errors(instance, child, root, path))
    expected = node.get("type")
    type_ok = {
        "object": lambda value: isinstance(value, dict),
        "array": lambda value: isinstance(value, list),
        "string": lambda value: isinstance(value, str),
        "integer": lambda value: isinstance(value, int) and not isinstance(value, bool),
        "boolean": lambda value: isinstance(value, bool),
    }
    if expected in type_ok and not type_ok[expected](instance):
        return [f"{path}: expected {expected}"]
    if "const" in node and instance != node["const"]:
        errors.append(f"{path}: expected const {node['const']!r}")
    if "enum" in node and instance not in node["enum"]:
        errors.append(f"{path}: expected one of {node['enum']!r}")
    if isinstance(instance, str) and "minLength" in node and len(instance) < node["minLength"]:
        errors.append(f"{path}: shorter than minLength")
    if isinstance(instance, (int, float)) and not isinstance(instance, bool) and "minimum" in node and instance < node["minimum"]:
        errors.append(f"{path}: below minimum")
    if isinstance(instance, dict):
        for key in node.get("required", []):
            if key not in instance:
                errors.append(f"{path}: missing required property {key}")
        properties = node.get("properties", {})
        if node.get("additionalProperties") is False:
            for key in instance:
                if key not in properties:
                    errors.append(f"{path}: unknown property {key}")
        for key, child in properties.items():
            if key in instance:
                errors.extend(schema_errors(instance[key], child, root, f"{path}.{key}"))
        additional = node.get("additionalProperties")
        if isinstance(additional, dict):
            for key, value in instance.items():
                if key not in properties:
                    errors.extend(schema_errors(value, additional, root, f"{path}.{key}"))
    if isinstance(instance, list) and isinstance(node.get("items"), dict):
        for index, value in enumerate(instance):
            errors.extend(schema_errors(value, node["items"], root, f"{path}[{index}]"))
    return errors


def write_temp_config(config: dict[str, Any]) -> Path:
    handle = tempfile.NamedTemporaryFile("w", suffix=".json", encoding="utf-8", delete=False)
    with handle:
        json.dump(config, handle)
    return Path(handle.name)


def load_evidence_json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8-sig"))


def validate_environment_evidence() -> dict[str, Any]:
    """Validate imported Orin/native/physical summaries and their raw files."""
    environment_path = ROOT / "evidence" / "environment-validation.json"
    native_path = ROOT / "evidence" / "orin-native-engine-10gbe.json"
    physical_path = ROOT / "evidence" / "orin-physical-validation.json"
    for path in (environment_path, native_path, physical_path):
        if not path.is_file():
            raise AssertionError(f"missing imported environment evidence: {path}")
    environment = load_evidence_json(environment_path)
    native = load_evidence_json(native_path)
    physical = load_evidence_json(physical_path)
    if environment.get("schema") != "DataRelay environment validation v1":
        raise AssertionError("unexpected environment validation schema")
    if native.get("schema") != "DataRelay Orin native Engine 10GbE validation v1":
        raise AssertionError("unexpected native Orin evidence schema")
    if physical.get("schema") != "DataRelay Orin physical validation v1":
        raise AssertionError("unexpected physical Orin evidence schema")
    if native.get("production_logic_modified") or physical.get("production_logic_modified"):
        raise AssertionError("environment evidence must state production logic was unchanged")
    native_build = native["native_build"]
    if native_build.get("rc") != 0 or "aarch64" not in native_build.get("target", ""):
        raise AssertionError("native Orin build evidence is not a successful aarch64 build")
    cross = native["datarelay"]["cross_10gbe"]
    if not (cross["frames_sent"] == cross["frames_received"] == cross["matched"] == 200):
        raise AssertionError("native Orin cross-run frame counts are incomplete")
    if cross["loss_count"] != 0 or cross["crc_bad_count"] != 0 or cross["sender_rc"] != 0 or cross["receiver_rc"] != 0:
        raise AssertionError("native Orin cross-run has loss, CRC, or process failures")
    if native["datarelay"]["loopback_control"].get("physical_link_claim") is not False:
        raise AssertionError("native loopback control must not be labeled physical evidence")
    physical_test = physical["datarelay_engine_test"]
    timing = physical_test["timing_analysis"]
    if physical_test["windows_engine"].get("frames_accepted") != 200:
        raise AssertionError("physical-link Windows Engine did not accept 200 frames")
    if not (timing["matched_frames"] == 200 and timing["loss_count"] == 0 and timing["crc_bad_count"] == 0):
        raise AssertionError("physical-link timing evidence is incomplete")
    if "not an Orin Engine test" not in " ".join(physical.get("limitations", [])):
        raise AssertionError("physical evidence must state that the Engine was Windows-only")
    if environment["orin"]["build_and_processes"].get("physical_nic_validation") != "not run":
        raise AssertionError("environment record must preserve the blocked native-environment result")
    raw_files = set(native.get("raw_files", [])) | set(physical.get("raw_files", []))
    missing = sorted(path for path in raw_files if not (ROOT / path).is_file())
    if missing:
        raise AssertionError(f"imported environment evidence is missing raw artifacts: {missing[:3]}")
    return {
        "native_frames": cross["matched"],
        "native_loss": cross["loss_count"],
        "physical_frames": timing["matched_frames"],
        "physical_loss": timing["loss_count"],
        "physical_engine": "windows",
        "orin_native_engine": True,
        "tauri": False,
        "raw_artifacts": len(raw_files),
    }


def run_schema_negative_cases(source: dict[str, Any], schema: dict[str, Any]) -> int:
    cases = []
    missing = copy.deepcopy(source)
    del missing["project_id"]
    cases.append(("missing_required_project_id", missing))
    enabled = copy.deepcopy(source)
    enabled["inputs"][0]["enabled"] = "disabled"
    cases.append(("enabled_must_be_boolean", enabled))
    framing = copy.deepcopy(source)
    framing["inputs"][0]["framing"]["fixed_bytes"] = -1
    cases.append(("framing_fixed_bytes_must_be_non_negative", framing))
    unknown = copy.deepcopy(source)
    unknown["__m7_unknown_field"] = True
    cases.append(("unknown_root_field", unknown))
    for label, case in cases:
        if not schema_errors(case, schema, schema):
            raise AssertionError(f"schema-only negative case unexpectedly passed: {label}")
    return len(cases)


def run_runtime_negative_cases(binary: Path, thermal: dict[str, Any], m4: dict[str, Any]) -> int:
    cases: list[tuple[str, dict[str, Any], bool, str]] = []
    disabled = copy.deepcopy(thermal)
    disabled["routes"][0]["enabled"] = False
    cases.append(("disabled_route_is_valid", disabled, True, "CONFIG_OK"))
    bad_enabled = copy.deepcopy(thermal)
    bad_enabled["routes"][0]["enabled"] = "no"
    cases.append(("enabled_type_is_runtime_rejected", bad_enabled, False, "invalid type"))
    bad_framing = copy.deepcopy(thermal)
    bad_framing["inputs"][0]["framing"]["fixed_bytes"] = 0
    cases.append(("framing_fixed_bytes_semantics", bad_framing, False, "fixed_bytes"))
    bad_mapobj_framing = copy.deepcopy(m4)
    bad_mapobj_framing["inputs"][0]["framing"]["fixed_bytes"] = 1
    cases.append(("mapobj_framing_must_be_zero", bad_mapobj_framing, False, "header-derived"))
    bad_adapter = copy.deepcopy(m4)
    bad_adapter["inputs"][0]["adapter"] = "generic"
    cases.append(("adapter_mode_pair", bad_adapter, False, "requires adapter mapobj"))
    bad_scope = copy.deepcopy(m4)
    bad_scope["inputs"][0]["localhost_scope"] = "bogus"
    cases.append(("localhost_scope_value", bad_scope, False, "unsupported 'bogus'"))
    bad_route_scope = copy.deepcopy(m4)
    bad_route_scope["outputs"][0]["localhost_scope"] = "orin"
    cases.append(("route_scope_pair", bad_route_scope, False, "does not match"))
    bad_unknown = copy.deepcopy(thermal)
    bad_unknown["__m7_unknown_field"] = True
    cases.append(("unknown_runtime_field", bad_unknown, False, "unknown field"))
    for label, case, expected_success, expected_text in cases:
        path = write_temp_config(case)
        try:
            output = check_config(binary, path, expected_success)
            if expected_text not in output:
                raise AssertionError(f"runtime case {label} lacked {expected_text!r}: {output!r}")
        finally:
            path.unlink(missing_ok=True)
    return len(cases)


def main() -> int:
    binary = engine_path()
    thermal_path = ROOT / "config" / "thermal-demo.json"
    m4_path = ROOT / "config" / "m4-three-link-sanitized.json"
    thermal = json.loads(thermal_path.read_text(encoding="utf-8"))
    m4 = json.loads(m4_path.read_text(encoding="utf-8"))
    schema = json.loads((ROOT / "config" / "datarelay.schema.json").read_text(encoding="utf-8"))
    if schema.get("$schema") != "https://json-schema.org/draft/2020-12/schema":
        raise AssertionError("configuration schema must declare JSON Schema 2020-12")
    if schema["properties"]["schema_version"].get("const") != 1:
        raise AssertionError("configuration schema must pin schema_version to 1")
    if not schema.get("x-runtime-semantic-constraints"):
        raise AssertionError("schema must document the runtime semantic layer")
    for example in (thermal_path, m4_path):
        if schema_errors(json.loads(example.read_text(encoding="utf-8")), schema, schema):
            raise AssertionError(f"checked-in example violates shared schema: {example}")
        check_config(binary, example, True)
    schema_cases = run_schema_negative_cases(thermal, schema)
    runtime_cases = run_runtime_negative_cases(binary, thermal, m4)
    environment = validate_environment_evidence()
    print(
        f"M7_CONFIG_VALIDATED examples=2 schema_negative_cases={schema_cases} "
        f"runtime_negative_cases={runtime_cases} "
        f"M7_ENVIRONMENT_VALIDATED native_frames={environment['native_frames']} "
        f"physical_frames={environment['physical_frames']} raw_artifacts={environment['raw_artifacts']} "
        f"physical_engine={environment['physical_engine']} tauri={environment['tauri']}"
    )
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError, RuntimeError, json.JSONDecodeError) as error:
        print(f"m7 validation failed: {error}", file=sys.stderr)
        raise SystemExit(1)
