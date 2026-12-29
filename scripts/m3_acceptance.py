"""M3 MapObj adapter acceptance and deterministic vector evidence."""

from __future__ import annotations

import hashlib
import json
import math
import struct
import subprocess
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VECTORS = ROOT / "docs" / "mapobj-test-vectors.json"
GOLDEN = ROOT / "docs" / "mapobj-golden.json"
EVIDENCE_JSON = ROOT / "evidence" / "m3_acceptance.json"
EVIDENCE_MD = ROOT / "evidence" / "m3_review.md"


def crc16(data: bytes) -> int:
    value = 0xFFFF
    for byte in data:
        value ^= byte << 8
        for _ in range(8):
            value = ((value << 1) ^ 0x1021) & 0xFFFF if value & 0x8000 else (value << 1) & 0xFFFF
    return value


def deterministic_golden(case: dict) -> dict:
    raw = bytes.fromhex(case["raw_input"]["bytes_hex"])
    obj = raw[80:124]
    identifier, cfd, height, object_type, error_x, error_y = struct.unpack_from("<6I", obj)
    x1, y1, x2, y2, state = struct.unpack_from("<4iI", obj, 24)
    orientation = round(math.degrees(math.atan2(y2 - y1, x2 - x1)) % 360 * 100)
    payload = bytearray(49_164)
    struct.pack_into("<H", payload, 0, 1)
    struct.pack_into(
        "<HBBHHHHIhhhh",
        payload,
        2,
        identifier,
        cfd,
        height,
        object_type,
        orientation,
        error_x,
        error_y,
        state,
        x1 * 10,
        y1 * 10,
        x2 * 10,
        y2 * 10,
    )
    sample_timestamp = struct.unpack_from("<Q", raw, 16)[0]
    struct.pack_into("<QH", payload, 49_154, sample_timestamp + 37_000_000_000, 49_164)
    packets = []
    for offset in range(0, len(payload), 1_400):
        fragment = payload[offset : offset + 1_400]
        header = struct.pack("<HBBHQIIHH", 0x55AA, 1, 2, 0, 7, offset // 1_400, len(fragment), offset // 1_400 + 1, 36)
        packet = header + fragment
        packet += struct.pack("<H", crc16(packet))
        packets.append(packet)
    return {
        "payload_sha256": hashlib.sha256(payload).hexdigest(),
        "datagram_count": len(packets),
        "datagram_sizes": [len(packets[0]), len(packets[-1])],
        "first_datagram_header_hex": packets[0][:26].hex(),
        "first_datagram_sha256": hashlib.sha256(packets[0]).hexdigest(),
        "last_datagram_sha256": hashlib.sha256(packets[-1]).hexdigest(),
        "first_datagram_crc16_le_hex": packets[0][-2:].hex(),
        "last_datagram_crc16_le_hex": packets[-1][-2:].hex(),
    }


def run(command: list[str]) -> dict:
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return {
        "command": command,
        "returncode": result.returncode,
        "stdout_tail": result.stdout[-4_000:],
        "stderr_tail": result.stderr[-4_000:],
    }


def main() -> int:
    started = datetime.now(timezone.utc).isoformat()
    commands = [
        ["cargo", "fmt", "--all", "--", "--check"],
        ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
        ["cargo", "test", "--workspace"],
        [
            "cargo",
            "test",
            "-p",
            "datarelay-engine",
            "rust_packetizer_matches_all_frozen_datagrams_byte_for_byte",
            "--",
            "--nocapture",
        ],
        [
            "cargo",
            "test",
            "-p",
            "datarelay-engine",
            "packetizer_fragment_boundaries_are_exact",
            "--",
            "--nocapture",
        ],
        [
            "cargo",
            "test",
            "-p",
            "datarelay-engine",
            "real_tcp_udp_loopback_fragment_send_and_timing",
            "--",
            "--nocapture",
        ],
        ["cargo", "build", "--workspace"],
        ["python", "scripts/m2_acceptance.py"],
    ]
    m2_evidence = ROOT / "evidence" / "m2_acceptance.json"
    m2_original = m2_evidence.read_bytes() if m2_evidence.exists() else None
    results = [run(command) for command in commands]
    if m2_original is not None:
        m2_evidence.write_bytes(m2_original)
    vectors = json.loads(VECTORS.read_text(encoding="utf-8"))
    first = vectors["cases"][0]
    vector_bytes = VECTORS.read_bytes()
    fingerprints = {
        "file_sha256": hashlib.sha256(vector_bytes).hexdigest(),
        "mapobj.valid_single_raw_sha256": hashlib.sha256(bytes.fromhex(first["raw_input"]["bytes_hex"])).hexdigest(),
        "golden_file_sha256": hashlib.sha256(GOLDEN.read_bytes()).hexdigest(),
    }
    rust_output_hash = None
    loopback_elapsed_ns = None
    for result in results:
        output = result["stdout_tail"] + result["stderr_tail"]
        marker = "M3_RUST_GOLDEN_SHA256="
        if marker in output:
            rust_output_hash = output.split(marker, 1)[1].splitlines()[0].strip()
        loopback_marker = "M3_LOOPBACK_ELAPSED_NS="
        if loopback_marker in output:
            loopback_elapsed_ns = int(output.split(loopback_marker, 1)[1].splitlines()[0].strip())
    evidence = {
        "schema_version": 1,
        "started": started,
        "finished": datetime.now(timezone.utc).isoformat(),
        "branch_base": "origin/phase/m2-runtime@b4d0bff",
        "commands": results,
        "passed": all(item["returncode"] == 0 for item in results),
        "frozen_vectors": fingerprints,
        "golden_bytes": deterministic_golden(first),
        "rust_output_sha256": rust_output_hash,
        "loopback": {
            "tcp_to_udp": "127.0.0.1 loopback listener/client and UDP receiver",
            "elapsed_ns": loopback_elapsed_ns,
            "fragment_sizes": [1428, 192],
            "mtu_boundary_test": "packetizer_fragment_boundaries_are_exact",
        },
        "automated_cases": [
            "legacy push Result signature and exhaustive two-variant public event matching",
            "decode then convert uses one parse result",
            "segmented TCP reads",
            "bad header is connection-fatal",
            "semantic-invalid frame followed by valid frame",
            "target filtering, cm-to-mm conversion, fixed zero-fill, and 36-fragment golden bytes",
            "A/B/C latest-only replacement with first-fragment send failure and residual cleanup",
            "independent packet counters for two RuntimeRoute instances",
            "real TCP/UDP localhost loopback with elapsed-time measurement",
            "fragment payload boundary sizes around the 1,400-byte limit",
            "M2 bind failure followed by successful rebind",
        ],
        "uncovered": [
            "No Studio or plugin field mapping was added.",
            "No real site network, physical MTU enforcement, loss, peer ACK, or site timing validation was run; localhost timing is recorded above.",
            "The M3 adapter remains a library layer. Generic M2 CLI/config/check-config/version behavior is unchanged and verified with thermal-demo.",
        ],
    }
    EVIDENCE_JSON.write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    EVIDENCE_MD.write_text(
        "# M3 MapObj adapter review\n\n"
        "The adapter is isolated in `engine/src/mapobj.rs`. It preserves the legacy `push` Result signature while `push_report` and `push_events` expose accumulated events plus header error and connection-closed state. The public `FrameEnvelope` retains its historical four-field layout, while a private adapter cache carries the parsed MapObj from decode to conversion without a second header/payload parse, covered by `decode_then_convert_uses_one_parse_result`. It decodes a fixed 64-byte TCP header, preserves `FrameEnvelope` boundaries and separate sample/send times, validates CRC/length/packet numbering, converts explicit MapObj fields to a fixed 49,164-byte FVUss payload, and packetizes one complete frame per route without interleaving. Header failures are connection-fatal. Semantic-invalid frames are reported as drop events so the decoder can continue with the next frame.\n\n"
        "The frozen vector and `docs/mapobj-golden.json` hashes plus the Rust-produced SHA-256 are recorded in `m3_acceptance.json`. The Rust golden test compares all 36 datagrams byte-for-byte against the checked-in vectors. A real localhost TCP client/server to UDP receiver test records elapsed time and validates 1,428/192-byte datagrams, while a dedicated boundary test covers exact, one-under, one-over, and final-payload lengths. Automated Rust tests cover segmented reads, both error classes, filtering, limits, zero-fill, fragmentation, latest-only A/B/C behavior, send failure, and route isolation. `scripts/m2_acceptance.py` covers thermal-demo regression, CLI compatibility, bind failure, and rebind.\n\n"
        "Uncovered items are real site networking, MTU/loss/timing/peer ACK validation, Studio, and plugin-style mappings. No performance redesign was attempted.\n",
        encoding="utf-8",
    )
    return 0 if evidence["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
