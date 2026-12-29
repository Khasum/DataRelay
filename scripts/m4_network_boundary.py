"""Executable production-network boundary probe.

The probe deliberately separates checks that can be automated from UDP delivery
that requires a peer packet capture. Run it on the PC or Orin host with the
site config. Without --execute it prints the exact checks without touching the
network.
"""
from __future__ import annotations

import argparse
import json
import platform
import socket
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path


def parse_endpoint(value: str) -> tuple[str, int]:
    host, port = value.rsplit(":", 1)
    return host, int(port)


def command_result(command: list[str], execute: bool) -> dict:
    if not execute:
        return {"command": command, "executed": False, "status": "planned"}
    result = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return {
        "command": command,
        "executed": True,
        "returncode": result.returncode,
        "status": "pass" if result.returncode == 0 else "fail",
        "stdout_tail": result.stdout[-2000:],
        "stderr_tail": result.stderr[-2000:],
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--config", required=True)
    parser.add_argument("--execute", action="store_true")
    parser.add_argument("--mtu-payload", type=int, default=1400)
    parser.add_argument("--timeout-ms", type=int, default=1500)
    parser.add_argument("--output", default="evidence/m4_network_boundary.json")
    args = parser.parse_args()
    config_path = Path(args.config)
    config = json.loads(config_path.read_text(encoding="utf-8"))
    checks = []
    failed = False
    for input_config in config.get("inputs", []):
        endpoint = input_config["bind"]
        host, port = parse_endpoint(endpoint)
        item = {"kind": "input", "id": input_config["id"], "endpoint": endpoint}
        try:
            addresses = socket.getaddrinfo(host, port, type=socket.SOCK_STREAM)
            item["dns_or_local_resolution"] = {"status": "pass", "addresses": sorted({str(value[4][0]) for value in addresses})}
        except OSError as error:
            item["dns_or_local_resolution"] = {"status": "fail", "error": str(error)}
            failed = True
        if args.execute and input_config["mode"] in {"tcp_listen", "mapobj_tcp_listen"}:
            started = time.perf_counter_ns()
            try:
                with socket.create_connection((host, port), timeout=args.timeout_ms / 1000):
                    pass
                item["tcp_reachability"] = {"status": "pass", "elapsed_ms": (time.perf_counter_ns() - started) / 1_000_000}
            except OSError as error:
                item["tcp_reachability"] = {"status": "fail", "error": str(error)}
                failed = True
        else:
            item["tcp_reachability"] = {"status": "planned"}
        checks.append(item)
    for output_config in config.get("outputs", []):
        endpoint = output_config["target"]
        host, port = parse_endpoint(endpoint)
        item = {"kind": "output", "id": output_config["id"], "endpoint": endpoint}
        try:
            addresses = socket.getaddrinfo(host, port, type=socket.SOCK_DGRAM)
            item["dns_or_local_resolution"] = {"status": "pass", "addresses": sorted({str(value[4][0]) for value in addresses})}
        except OSError as error:
            item["dns_or_local_resolution"] = {"status": "fail", "error": str(error)}
            failed = True
        if platform.system().lower().startswith("windows"):
            command = ["ping", "-n", "1", "-w", str(args.timeout_ms), "-f", "-l", str(args.mtu_payload), host]
        else:
            command = ["ping", "-c", "1", "-W", str(max(1, args.timeout_ms // 1000)), "-M", "do", "-s", str(args.mtu_payload), host]
        item["mtu_probe"] = command_result(command, args.execute)
        if item["mtu_probe"].get("status") == "fail":
            failed = True
        item["udp_delivery"] = {
            "status": "manual_capture_required",
            "reason": "UDP sendto has no delivery acknowledgement",
            "next_step": "capture at the configured peer and compare all 36 datagrams, CRC16, sequence 1..36, and packet counters",
        }
        checks.append(item)
    if platform.system().lower().startswith("windows"):
        interface_command = ["ipconfig", "/all"]
    else:
        interface_command = ["ip", "-brief", "addr"]
    evidence = {
        "schema_version": 1,
        "started": datetime.now(timezone.utc).isoformat(),
        "config": str(config_path),
        "execute": args.execute,
        "checks": checks,
        "interface_inventory": command_result(interface_command, args.execute),
        "passed": not failed,
        "boundary": "A pass proves name resolution, optional TCP reachability, and an MTU-sized ping probe from this host. It cannot prove remote UDP receipt. Production sign-off requires a peer packet capture and a physical NIC/interface record on PC and Orin ARM64/Ubuntu.",
    }
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"passed": evidence["passed"], "checks": len(checks), "output": str(output)}))
    return 0 if evidence["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
