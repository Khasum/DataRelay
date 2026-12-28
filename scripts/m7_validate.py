"""Validate schema structure and Rust runtime semantics for M7 examples.

The JSON Schema layer checks portable shape and primitive types. The engine's
``--check-config`` layer checks cross-field and deployment semantics. Keeping
the two sets explicit prevents a schema-only pass from being mistaken for a
runtime acceptance.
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
ENDPOINT_KEYS = {
    "id", "mode", "adapter", "bind", "target", "protocol", "enabled",
    "fragmentation", "framing", "localhost_scope",
}
ROOT_KEYS = {"schema_version", "project_id", "revision", "deployment", "protocols", "inputs", "outputs", "routes"}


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
        encoding="utf-8",
        errors="replace",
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


def schema_shape_errors(config: dict[str, Any]) -> list[str]:
    """Small dependency-free checker for the structural schema contract."""
    errors: list[str] = []
    unknown = set(config) - ROOT_KEYS
    missing = {"schema_version", "project_id", "revision", "protocols", "inputs", "outputs", "routes"} - set(config)
    errors.extend(f"root unknown field {key}" for key in sorted(unknown))
    errors.extend(f"root missing field {key}" for key in sorted(missing))
    if config.get("schema_version") != 1:
        errors.append("schema_version must be 1")
    if not isinstance(config.get("project_id"), str) or not config.get("project_id", "").strip():
        errors.append("project_id must be a non-empty string")
    if not isinstance(config.get("revision"), int) or isinstance(config.get("revision"), bool) or config["revision"] < 0:
        errors.append("revision must be a non-negative integer")
    deployment = config.get("deployment")
    if deployment is not None:
        if not isinstance(deployment, dict):
            errors.append("deployment must be an object")
        else:
            extra = set(deployment) - {"platform", "localhost_scope"}
            errors.extend(f"deployment unknown field {key}" for key in sorted(extra))
            for key in ("platform", "localhost_scope"):
                if key in deployment and not isinstance(deployment[key], str):
                    errors.append(f"deployment.{key} must be a string")

    protocols = config.get("protocols")
    if not isinstance(protocols, list):
        errors.append("protocols must be an array")
    else:
        for index, protocol in enumerate(protocols):
            prefix = f"protocols[{index}]"
            if not isinstance(protocol, dict):
                errors.append(f"{prefix} must be an object")
                continue
            extra = set(protocol) - {"id", "bytes", "fields"}
            errors.extend(f"{prefix} unknown field {key}" for key in sorted(extra))
            if not isinstance(protocol.get("id"), str) or not protocol.get("id", "").strip():
                errors.append(f"{prefix}.id must be a non-empty string")
            if not isinstance(protocol.get("bytes"), int) or isinstance(protocol.get("bytes"), bool) or protocol["bytes"] < 1:
                errors.append(f"{prefix}.bytes must be a positive integer")
            fields = protocol.get("fields")
            if not isinstance(fields, list):
                errors.append(f"{prefix}.fields must be an array")
            else:
                for field_index, field in enumerate(fields):
                    fp = f"{prefix}.fields[{field_index}]"
                    if not isinstance(field, dict):
                        errors.append(f"{fp} must be an object")
                        continue
                    extra = set(field) - {"name", "type", "offset"}
                    errors.extend(f"{fp} unknown field {key}" for key in sorted(extra))
                    if not isinstance(field.get("name"), str) or not field.get("name", "").strip():
                        errors.append(f"{fp}.name must be a non-empty string")
                    if not isinstance(field.get("type"), str):
                        errors.append(f"{fp}.type must be a string")
                    if not isinstance(field.get("offset"), int) or isinstance(field.get("offset"), bool) or field["offset"] < 0:
                        errors.append(f"{fp}.offset must be a non-negative integer")

    for collection, required in (("inputs", {"id", "mode", "bind", "protocol"}), ("outputs", {"id", "mode", "target", "protocol"})):
        values = config.get(collection)
        if not isinstance(values, list):
            errors.append(f"{collection} must be an array")
            continue
        for index, endpoint in enumerate(values):
            prefix = f"{collection}[{index}]"
            if not isinstance(endpoint, dict):
                errors.append(f"{prefix} must be an object")
                continue
            extra = set(endpoint) - ENDPOINT_KEYS
            errors.extend(f"{prefix} unknown field {key}" for key in sorted(extra))
            errors.extend(f"{prefix} missing field {key}" for key in sorted(required - set(endpoint)))
            for key in ("id", "mode", "protocol", "bind", "target", "adapter", "localhost_scope"):
                if key in endpoint and not isinstance(endpoint[key], str):
                    errors.append(f"{prefix}.{key} must be a string")
            if "enabled" in endpoint and not isinstance(endpoint["enabled"], bool):
                errors.append(f"{prefix}.enabled must be boolean")
            if "fragmentation" in endpoint and endpoint["fragmentation"] not in ("none", "disabled"):
                errors.append(f"{prefix}.fragmentation has unsupported structural value")
            if "framing" in endpoint:
                framing = endpoint["framing"]
                if not isinstance(framing, dict) or set(framing) - {"fixed_bytes"} or "fixed_bytes" not in framing:
                    errors.append(f"{prefix}.framing must contain only fixed_bytes")
                elif not isinstance(framing["fixed_bytes"], int) or isinstance(framing["fixed_bytes"], bool) or framing["fixed_bytes"] < 0:
                    errors.append(f"{prefix}.framing.fixed_bytes must be a non-negative integer")

    routes = config.get("routes")
    if not isinstance(routes, list):
        errors.append("routes must be an array")
    else:
        for index, route in enumerate(routes):
            prefix = f"routes[{index}]"
            if not isinstance(route, dict):
                errors.append(f"{prefix} must be an object")
                continue
            allowed = {"id", "from", "to", "map", "on_overflow", "enabled", "queue"}
            errors.extend(f"{prefix} unknown field {key}" for key in sorted(set(route) - allowed))
            errors.extend(f"{prefix} missing field {key}" for key in sorted({"id", "from", "to", "map", "on_overflow", "queue"} - set(route)))
            for key in ("id", "from", "to", "on_overflow"):
                if key in route and not isinstance(route[key], str):
                    errors.append(f"{prefix}.{key} must be a string")
            if "enabled" in route and not isinstance(route["enabled"], bool):
                errors.append(f"{prefix}.enabled must be boolean")
            if not isinstance(route.get("map"), dict):
                errors.append(f"{prefix}.map must be an object")
            queue = route.get("queue")
            if not isinstance(queue, dict):
                errors.append(f"{prefix}.queue must be an object")
            else:
                errors.extend(f"{prefix}.queue unknown field {key}" for key in sorted(set(queue) - {"mode", "max_frames", "max_bytes", "when_full"}))
                for key in ("mode", "when_full"):
                    if key in queue and not isinstance(queue[key], str):
                        errors.append(f"{prefix}.queue.{key} must be a string")
                for key in ("max_frames", "max_bytes"):
                    if key not in queue or not isinstance(queue[key], int) or isinstance(queue[key], bool) or queue[key] < 1:
                        errors.append(f"{prefix}.queue.{key} must be a positive integer")
    return errors


def write_temp_config(config: dict[str, Any]) -> Path:
    handle = tempfile.NamedTemporaryFile("w", suffix=".json", encoding="utf-8", delete=False)
    with handle:
        json.dump(config, handle)
    return Path(handle.name)


def run_schema_negative_cases(source: dict[str, Any]) -> int:
    cases: list[tuple[str, dict[str, Any]]] = []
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
        errors = schema_shape_errors(case)
        if not errors:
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
    for example in (thermal_path, m4_path):
        check_config(binary, example, True)
    schema = ROOT / "config" / "datarelay.schema.json"
    parsed_schema = json.loads(schema.read_text(encoding="utf-8"))
    if parsed_schema.get("$schema") != "https://json-schema.org/draft/2020-12/schema":
        raise AssertionError("configuration schema must declare JSON Schema 2020-12")
    if parsed_schema["properties"]["schema_version"].get("const") != 1:
        raise AssertionError("configuration schema must pin schema_version to 1")
    if not parsed_schema.get("x-runtime-semantic-constraints"):
        raise AssertionError("schema must document the runtime semantic layer")
    schema_cases = run_schema_negative_cases(thermal)
    runtime_cases = run_runtime_negative_cases(binary, thermal, m4)
    print(f"M7_CONFIG_VALIDATED examples=2 schema_negative_cases={schema_cases} runtime_negative_cases={runtime_cases}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError, RuntimeError, json.JSONDecodeError) as error:
        print(f"m7 validation failed: {error}", file=sys.stderr)
        raise SystemExit(1)
