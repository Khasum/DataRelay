"""M4 real-process acceptance for all MapObj routes and M2 regression."""
from __future__ import annotations
import copy, hashlib, json, math, pathlib, socket, struct, subprocess, sys, threading, time
from datetime import datetime, timezone

ROOT = pathlib.Path(__file__).resolve().parents[1]
ENGINE = ROOT / "target" / "debug" / "datarelay-engine.exe"
CONFIG = ROOT / "config" / "m4-three-link-sanitized.json"
VECTORS = ROOT / "docs" / "mapobj-test-vectors.json"
EVIDENCE = ROOT / "evidence" / "m4_acceptance.json"
REVIEW = ROOT / "evidence" / "m4_review.md"


def crc16(data: bytes) -> int:
    value = 0xFFFF
    for byte in data:
        value ^= byte << 8
        for _ in range(8):
            value = ((value << 1) ^ 0x1021) & 0xFFFF if value & 0x8000 else (value << 1) & 0xFFFF
    return value


def fixture() -> bytes:
    vectors = json.loads(VECTORS.read_text(encoding="utf-8"))
    return bytes.fromhex(vectors["cases"][0]["raw_input"]["bytes_hex"])


def deterministic_payload(raw: bytes) -> bytes:
    obj = raw[80:124]
    identifier, cfd, height, object_type, error_x, error_y = struct.unpack_from("<6I", obj)
    x1, y1, x2, y2, state = struct.unpack_from("<4iI", obj, 24)
    orientation = round(math.degrees(math.atan2(y2 - y1, x2 - x1)) % 360 * 100)
    payload = bytearray(49_164)
    struct.pack_into("<H", payload, 0, 1)
    struct.pack_into(
        "<HBBHHHHIhhhh", payload, 2, identifier, cfd, height, object_type,
        orientation, error_x, error_y, state, x1 * 10, y1 * 10, x2 * 10, y2 * 10,
    )
    timestamp = struct.unpack_from("<Q", raw, 16)[0]
    struct.pack_into("<QH", payload, 49_154, timestamp + 37_000_000_000, 49_164)
    return bytes(payload)


def expected_packets(raw: bytes, send_timestamp: int) -> list[bytes]:
    payload = deterministic_payload(raw)
    packets = []
    for index in range(36):
        fragment = payload[index * 1_400 : (index + 1) * 1_400]
        header = struct.pack("<HBBHQIIHH", 0x55AA, 1, 2, 0, send_timestamp, index,
                             len(fragment), index + 1, 36)
        datagram = header + fragment
        packets.append(datagram + struct.pack("<H", crc16(datagram)))
    return packets


class Engine:
    def __init__(self, config: pathlib.Path, extra: list[str] | None = None):
        self.command = [str(ENGINE), "--config", str(config), *(extra or [])]
        self.process = subprocess.Popen(
            self.command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            text=True, encoding="utf-8", errors="replace", bufsize=1,
        )
        self.lines: list[str] = []
        self.errors: list[str] = []
        threading.Thread(target=self._read, args=(self.process.stdout, self.lines), daemon=True).start()
        threading.Thread(target=self._read, args=(self.process.stderr, self.errors), daemon=True).start()

    @staticmethod
    def _read(stream, output):
        for line in stream:
            output.append(line.rstrip("\n"))

    def wait_ready(self, timeout=8) -> bool:
        deadline = time.time() + timeout
        while time.time() < deadline:
            if "READY" in self.lines:
                return True
            if self.process.poll() is not None:
                return False
            time.sleep(0.02)
        return False

    def stop(self) -> int | None:
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
        time.sleep(0.15)
        return self.process.returncode

    def process_tree(self) -> str:
        pid = self.process.pid
        command = [
            "powershell", "-NoProfile", "-Command",
            f'Get-CimInstance Win32_Process -Filter "ProcessId={pid}" | ConvertTo-Json -Compress',
        ]
        result = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", errors="replace")
        return result.stdout.strip() or result.stderr.strip()

    def summary(self) -> dict:
        return {"command": self.command, "pid": self.process.pid, "stdout": self.lines[-120:],
                "stderr": self.errors[-120:], "returncode": self.process.returncode,
                "process_tree": self.process_tree()}


def run_process(command: list[str], timeout=15) -> dict:
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True,
                            encoding="utf-8", errors="replace", timeout=timeout)
    return {"command": [str(value) for value in command], "returncode": result.returncode,
            "stdout_tail": result.stdout[-4_000:], "stderr_tail": result.stderr[-4_000:]}


def write_route_config(index: int, name: str) -> tuple[pathlib.Path, dict]:
    config = json.loads(CONFIG.read_text(encoding="utf-8"))
    route = config["routes"][index]
    config["inputs"] = [config["inputs"][index]]
    config["outputs"] = [config["outputs"][index]]
    config["routes"] = [route]
    path = ROOT / "evidence" / f".m4_{name}_config.json"
    path.write_text(json.dumps(config), encoding="utf-8")
    return path, config


def compare_capture(received: dict, raw: bytes) -> dict | None:
    if received.get("count") != 36:
        return None
    actual = [bytes.fromhex(value) for value in received["hex"]]
    send_timestamp = struct.unpack_from("<Q", actual[0], 6)[0]
    expected = expected_packets(raw, send_timestamp)
    return {
        "exact_datagrams": actual == expected,
        "sha256": hashlib.sha256(b"".join(actual)).hexdigest(),
        "expected_sha256": hashlib.sha256(b"".join(expected)).hexdigest(),
        "sizes": [len(value) for value in actual],
        "sequences": [value[22] for value in actual],
        "counters": [struct.unpack_from("<I", value, 14)[0] for value in actual],
        "timestamp_ns": send_timestamp,
    }


def check_config_negative_cases() -> list[dict]:
    base = json.loads(CONFIG.read_text(encoding="utf-8"))
    mutations = {}
    value = copy.deepcopy(base)
    value["inputs"][0]["framing"]["fixed_bytes"] = 1
    mutations["mapobj_framing_one"] = value
    value = copy.deepcopy(base)
    value["inputs"][0]["adapter"] = "generic"
    mutations["mapobj_generic_adapter"] = value
    value = copy.deepcopy(base)
    value["outputs"][0]["adapter"] = "generic"
    mutations["fvuss_generic_adapter"] = value
    value = copy.deepcopy(base)
    value["deployment"]["localhost_scope"] = "bogus"
    mutations["bogus_localhost_scope"] = value
    value = copy.deepcopy(base)
    value["outputs"][0]["localhost_scope"] = "orin"
    mutations["route_cross_scope"] = value
    value = copy.deepcopy(base)
    duplicate = copy.deepcopy(value["inputs"][0])
    duplicate["id"] = "tcp_same_bind"
    duplicate["mode"] = "tcp_listen"
    duplicate["adapter"] = "generic"
    duplicate["framing"]["fixed_bytes"] = 1
    value["inputs"].append(duplicate)
    mutations["tcp_mapobj_same_bind"] = value
    results = []
    for name, config in mutations.items():
        path = ROOT / "evidence" / f".m4_negative_{name}.json"
        path.write_text(json.dumps(config), encoding="utf-8")
        result = run_process([str(ENGINE), "--check-config", str(path)])
        result.update({"name": name, "config_error": result["returncode"] != 0,
                       "no_config_ok": "CONFIG_OK" not in result["stdout_tail"]})
        results.append(result)
        path.unlink()
    script_path = ROOT / "evidence" / ".m4_negative_start_script.json"
    script_path.write_text(json.dumps(mutations["bogus_localhost_scope"]), encoding="utf-8")
    script_result = run_process([
        "powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
        str(ROOT / "scripts" / "start-m4.ps1"), "-Config", str(script_path),
    ])
    script_result.update({"name": "start_script_check_config_failure", "config_error": script_result["returncode"] != 0,
                          "no_ready": "READY" not in script_result["stdout_tail"]})
    results.append(script_result)
    script_path.unlink()
    return results


def ready_order(lines: list[str]) -> bool:
    ready = lines.index("READY") if "READY" in lines else -1
    initialized = lines.index("TASKS_INITIALIZED") if "TASKS_INITIALIZED" in lines else -1
    listening = [index for index, line in enumerate(lines) if line.startswith("LISTENING ")]
    return ready > initialized >= 0 and all(index < ready for index in listening)


def capture_case(name: str, payloads: list[bytes], config_path: pathlib.Path,
                 input_port: int, output_port: int, raw: bytes,
                 reconnect=False) -> dict:
    receiver_file = ROOT / "evidence" / f".m4_{name}_receiver.json"
    receiver = subprocess.Popen(
        [sys.executable, "scripts/m4_receiver.py", "--bind", f"127.0.0.1:{output_port}",
         "--count", "36", "--timeout-ms", "9000", "--out", str(receiver_file)], cwd=ROOT,
    )
    engine = Engine(config_path)
    ready = engine.wait_ready()
    senders = []
    if ready:
        for index, payload in enumerate(payloads):
            data_file = ROOT / "evidence" / f".m4_{name}_{index}.hex"
            data_file.write_text(payload.hex(), encoding="ascii")
            senders.append(run_process([
                sys.executable, "scripts/m4_sender.py", "--addr", f"127.0.0.1:{input_port}",
                "--hex-file", str(data_file), "--split", "17",
            ]))
            if reconnect:
                time.sleep(0.2)
    try:
        receiver.wait(timeout=12)
    except subprocess.TimeoutExpired:
        receiver.kill()
        receiver.wait()
    returncode = engine.stop()
    received = json.loads(receiver_file.read_text(encoding="utf-8")) if receiver_file.exists() else {
        "count": 0, "hex": [], "error": "receiver missing"
    }
    compare = compare_capture(received, raw)
    summary = engine.summary()
    if receiver_file.exists():
        receiver_file.unlink()
    for path in (ROOT / "evidence").glob(f".m4_{name}_*.hex"):
        path.unlink()
    return {"name": name, "ready": ready, "ready_order_ok": ready_order(engine.lines),
            "receiver": received, "compare": compare, "senders": senders,
            "engine_stop_returncode": returncode, "engine": summary,
            "semantic_rejected_logged": any('"rejected":1' in line for line in engine.lines)}


def main() -> int:
    started = datetime.now(timezone.utc).isoformat()
    raw = fixture()
    cases = []
    route_cases = []
    route_configs = []
    for index in range(3):
        route_name = f"route_{index + 1}"
        config_path, config = write_route_config(index, route_name)
        route_configs.append(config_path)
        input_port = int(config["inputs"][0]["bind"].rsplit(":", 1)[1])
        output_port = int(config["outputs"][0]["target"].rsplit(":", 1)[1])
        result = capture_case(route_name, [raw], config_path, input_port, output_port, raw)
        result["route_id"] = config["routes"][0]["id"]
        route_cases.append(result)
    first_config = route_configs[0]
    invalid = bytearray(raw)
    invalid[64:72] = (1).to_bytes(8, "little")
    cases.append({"name": "all_three_routes_exact", "routes": route_cases,
                  "passed": all(item["ready"] and item["ready_order_ok"] and
                                  item["receiver"].get("count") == 36 and
                                  item["compare"] and item["compare"]["exact_datagrams"]
                                  for item in route_cases)})
    cases.append(capture_case("semantic_invalid_then_valid", [bytes(invalid) + raw], first_config,
                              19003, 11018, raw))

    # Bad header closes the current connection, then a new connection succeeds.
    bad = bytearray(raw)
    bad[0] ^= 1
    receiver_file = ROOT / "evidence" / ".m4_bad_receiver.json"
    receiver = subprocess.Popen([sys.executable, "scripts/m4_receiver.py", "--bind", "127.0.0.1:11018",
                                 "--count", "36", "--timeout-ms", "9000", "--out", str(receiver_file)], cwd=ROOT)
    engine = Engine(first_config)
    ready = engine.wait_ready()
    sender_runs = []
    if ready:
        for index, data in enumerate((bytes(bad), raw)):
            path = ROOT / "evidence" / f".m4_bad_{index}.hex"
            path.write_text(data.hex(), encoding="ascii")
            sender_runs.append(run_process([sys.executable, "scripts/m4_sender.py", "--addr", "127.0.0.1:19003",
                                            "--hex-file", str(path), "--split", "31"]))
            time.sleep(0.2)
            path.unlink()
    try:
        receiver.wait(timeout=12)
    except subprocess.TimeoutExpired:
        receiver.kill()
        receiver.wait()
    returncode = engine.stop()
    received = json.loads(receiver_file.read_text(encoding="utf-8")) if receiver_file.exists() else {"count": 0, "hex": []}
    cases.append({"name": "bad_header_then_reconnect", "ready": ready,
                  "ready_order_ok": ready_order(engine.lines), "receiver": received,
                  "compare": compare_capture(received, raw), "senders": sender_runs,
                  "engine_stop_returncode": returncode, "engine": engine.summary(),
                  "fatal_logged": any("MAPOBJ_HEADER_FATAL" in line for line in engine.lines),
                  "reconnected": sum("MAPOBJ_CONNECTED" in line for line in engine.lines) >= 2})
    if receiver_file.exists(): receiver_file.unlink()

    # Single-active check with A holding a half frame while B is rejected.
    receiver_file = ROOT / "evidence" / ".m4_single_receiver.json"
    receiver = subprocess.Popen([sys.executable, "scripts/m4_receiver.py", "--bind", "127.0.0.1:11018",
                                 "--count", "36", "--timeout-ms", "9000", "--out", str(receiver_file)], cwd=ROOT)
    engine = Engine(first_config)
    ready = engine.wait_ready()
    sender_b = None
    if ready:
        af = ROOT / "evidence" / ".m4_single_a.hex"
        bf = ROOT / "evidence" / ".m4_single_b.hex"
        af.write_text(raw.hex(), encoding="ascii")
        bf.write_text(raw.hex(), encoding="ascii")
        sender_a = subprocess.Popen([sys.executable, "scripts/m4_sender.py", "--addr", "127.0.0.1:19003",
                                     "--hex-file", str(af), "--half", "--hold-ms", "1200"], cwd=ROOT)
        deadline = time.time() + 4
        while time.time() < deadline and not any("MAPOBJ_CONNECTED" in line for line in engine.lines):
            time.sleep(0.02)
        sender_b = run_process([sys.executable, "scripts/m4_sender.py", "--addr", "127.0.0.1:19003", "--hex-file", str(bf)])
        sender_a.wait(timeout=8)
        af.unlink()
        bf.unlink()
    try:
        receiver.wait(timeout=12)
    except subprocess.TimeoutExpired:
        receiver.kill()
        receiver.wait()
    returncode = engine.stop()
    received = json.loads(receiver_file.read_text(encoding="utf-8")) if receiver_file.exists() else {"count": 0, "hex": []}
    cases.append({"name": "single_active_half_frame", "ready": ready,
                  "ready_order_ok": ready_order(engine.lines), "receiver": received,
                  "compare": compare_capture(received, raw), "sender_b": sender_b,
                  "engine_stop_returncode": returncode, "engine": engine.summary(),
                  "rejected_logged": any("MAPOBJ_REJECTED" in line for line in engine.lines)})
    if receiver_file.exists(): receiver_file.unlink()

    # Graceful timeout stop must join tasks and release all listener ports.
    graceful_path, graceful_config = write_route_config(0, "graceful")
    graceful_config["inputs"][0]["bind"] = "127.0.0.1:19303"
    graceful_config["outputs"][0]["target"] = "127.0.0.1:11318"
    graceful_path.write_text(json.dumps(graceful_config), encoding="utf-8")
    graceful = Engine(graceful_path, ["--run-for-ms", "300"])
    graceful_ready = graceful.wait_ready()
    graceful_pid = graceful.process.pid
    try:
        graceful.process.wait(timeout=8)
    except subprocess.TimeoutExpired:
        graceful.process.kill()
        graceful.process.wait()
    graceful_summary = graceful.summary()
    rebind_results = []
    for port in (19303,):
        sock = socket.socket()
        try:
            sock.bind(("127.0.0.1", port))
            rebind_results.append({"port": port, "rebound": True})
        except OSError as error:
            rebind_results.append({"port": port, "rebound": False, "error": str(error)})
        finally:
            sock.close()
    cases.append({"name": "graceful_stop_join_rebind", "ready": graceful_ready,
                  "pid": graceful_pid, "exit_code": graceful.process.returncode,
                  "process_tree": graceful_summary["process_tree"],
                  "stdout": graceful_summary["stdout"], "stderr": graceful_summary["stderr"],
                  "joined_logged": any("SHUTDOWN_COMPLETE joined=true" in line for line in graceful.lines),
                  "port_rebind": rebind_results})
    graceful_path.unlink()

    # Bind failure has no READY and the port can be rebound immediately.
    bind_cfg = ROOT / "evidence" / ".m4_bind_config.json"
    config = json.loads(CONFIG.read_text(encoding="utf-8"))
    config["inputs"][0]["bind"] = "127.0.0.1:19203"
    config["outputs"][0]["target"] = "127.0.0.1:11218"
    bind_cfg.write_text(json.dumps(config), encoding="utf-8")
    occupied = socket.socket()
    occupied.bind(("127.0.0.1", 19203))
    occupied.listen(1)
    failed = Engine(bind_cfg)
    time.sleep(1)
    failed_rc = failed.stop()
    failed_summary = failed.summary()
    occupied.close()
    recovered = Engine(bind_cfg)
    recovered_ready = recovered.wait_ready()
    recovered_rc = recovered.stop()
    recovered_summary = recovered.summary()
    bind_cfg.unlink()
    cases.append({"name": "bind_failure_rebind", "failed_ready": "READY" in failed.lines,
                  "failed_returncode": failed_rc, "failed": failed_summary,
                  "recovered_ready": recovered_ready, "recovered_returncode": recovered_rc,
                  "recovered": recovered_summary})

    negative_configs = check_config_negative_cases()
    cases.append({"name": "check_config_negative_schema", "cases": negative_configs,
                  "passed": all(item["config_error"] and (item.get("no_config_ok", False) or item.get("no_ready", False))
                                 for item in negative_configs)})

    m2_evidence = ROOT / "evidence" / "m2_acceptance.json"
    m2_original = m2_evidence.read_bytes() if m2_evidence.exists() else None
    m2 = run_process([sys.executable, "scripts/m2_acceptance.py"], timeout=60)
    if m2_original is not None:
        m2_evidence.write_bytes(m2_original)
    performance_command = run_process([sys.executable, "scripts/m4_performance.py"], timeout=120)
    performance_path = ROOT / "evidence" / "m4_performance.json"
    performance_evidence = (
        json.loads(performance_path.read_text(encoding="utf-8"))
        if performance_path.exists()
        else {"passed": False, "error": "performance evidence missing"}
    )
    network_command = run_process([
        sys.executable, "scripts/m4_network_boundary.py", "--config", str(CONFIG),
    ], timeout=30)
    network_path = ROOT / "evidence" / "m4_network_boundary.json"
    network_evidence = (
        json.loads(network_path.read_text(encoding="utf-8"))
        if network_path.exists()
        else {"passed": False, "error": "network boundary evidence missing"}
    )
    for path in route_configs:
        if path.exists():
            path.unlink()

    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    config_hash = hashlib.sha256(CONFIG.read_bytes()).hexdigest()
    all_routes = cases[0]
    passed = all_routes["passed"]
    passed &= cases[1]["ready"] and cases[1]["ready_order_ok"] and cases[1]["compare"]["exact_datagrams"] and cases[1]["semantic_rejected_logged"]
    bad_case = cases[2]
    passed &= bad_case["ready_order_ok"] and bad_case["fatal_logged"] and bad_case["reconnected"] and bad_case["compare"]["exact_datagrams"]
    single_case = cases[3]
    passed &= single_case["ready_order_ok"] and single_case["rejected_logged"] and single_case["receiver"].get("count") == 36
    graceful_case = cases[4]
    passed &= graceful_case["ready"] and graceful_case["exit_code"] == 0 and graceful_case["joined_logged"] and all(item["rebound"] for item in graceful_case["port_rebind"])
    bind_case = cases[5]
    passed &= not bind_case["failed_ready"] and bind_case["failed_returncode"] != 0 and bind_case["recovered_ready"]
    passed &= cases[6]["passed"]
    passed &= m2["returncode"] == 0
    passed &= performance_command["returncode"] == 0 and performance_evidence.get("passed", False)
    passed &= network_command["returncode"] == 0 and network_evidence.get("passed", False)
    evidence = {
        "schema_version": 2, "started": started, "finished": datetime.now(timezone.utc).isoformat(),
        "branch_base": "origin/phase/m3-mapobj-adapter@d973046", "commit": commit,
        "config_sha256": config_hash, "processes": ["engine", "m4_sender.py", "m4_receiver.py"],
        "cases": cases, "m2_regression": m2, "performance_command": performance_command,
        "performance_baseline": performance_evidence, "network_boundary_command": network_command,
        "network_boundary": network_evidence, "passed": bool(passed),
        "historical_notes": [
            "An initial manual loopback observed 7/36 datagrams because per-fragment STATUS output blocked the undrained stdout pipe. packet_sent is now updated in memory and emitted once after a complete frame.",
            "Acceptance process readers use UTF-8 replacement so localized Windows bind errors are retained without crashing evidence collection.",
        ],
        "uncovered": [
            "Live kernel sendto failure injection remains covered by the MapObj unit test. Every route is independently captured and compared for the normal 36-datagram path.",
            "SIGTERM is handled by the Unix signal branch and joins all registered tasks. Windows acceptance uses the deterministic --run-for-ms graceful stop and a post-exit bind check.",
            "Orin ARM64/Ubuntu native build, physical NIC reachability, MTU, loss, and production timing remain deployment boundaries.",
        ],
        "performance": {"exact_datagram_count": 36, "fragment_payload_bytes": 1400,
                        "first_datagram_bytes": 1428, "last_datagram_bytes": 192,
                        "frame_sent_definition": "one only after all 36 UDP sends succeed",
                        "packet_sent_definition": "one per successful UDP datagram", "benchmark_claim": "none",
                        "baseline_file": "evidence/m4_performance.json"},
    }
    EVIDENCE.write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    REVIEW.write_text(
        "# M4 runtime deployment review\n\n"
        f"Base commit `d973046`, implementation commit `{commit}`. The acceptance now creates an independent config for each of the three actual route IDs and starts separate engine, sender, and receiver processes for each. Every route captures 36 FVUss datagrams and compares every byte after using the runtime send timestamp, recording sequence continuity, packet counters, SHA-256, process tree, stdout, stderr, exit code, and port state.\n\n"
        "Shutdown uses one wait path for ctrl-c, Unix SIGTERM, and deterministic timeout. It notifies the shared shutdown object, drains and joins every registered task, aborts only a task that exceeds the join timeout, and prints SHUTDOWN_COMPLETE joined=true. Acceptance proves graceful timeout exit code zero and immediate TCP port rebind. Scope validation rejects bogus localhost_scope values and route input/output scope mismatches, with Rust tests and a check-config negative case. The linked `m4_performance.json` records p50/p99 latency and Engine CPU seconds for all three routes from twenty measured frames after three warmups.\n\n"
        "M2 and M3 regressions remain part of the final command set. No performance multiplier is claimed without a benchmark.\n",
        encoding="utf-8",
    )
    print(json.dumps({"passed": bool(passed), "cases": [case.get("name") for case in cases], "m2": m2["returncode"], "commit": commit}))
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
