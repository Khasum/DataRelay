# M6 performance and fault-injection review

## Reproducibility and fingerprint

The acceptance run is on Windows x86-64 from `phase/m6-performance`, based on `origin/phase/m3-mapobj-adapter@c7d5f23`. The benchmark source commit is `cfda3b9fb69f5f640e53075afebd4e437640f25b`. The source fingerprint `4242b1818f1b46633c277220b6bfb891e72f26a569db17b2f8b3c6aa9facd58e` is generated from the actual SHA-256 values of `Cargo.lock`, `tools/Cargo.toml`, `tools/src/bin/m6_benchmark.rs`, and `scripts/m6_acceptance.py`. The same value is written into evidence, benchmark output, and the generated PR body. `scripts/m6_acceptance.py --verify-pr` asserts all three and the live PR body agree.

The command list records fmt, Clippy, workspace tests, release build, WSL2 probe, and the release benchmark command. The existing Rust 1.96 Clippy `chunks-exact-to-as-chunks` warning in the inherited Engine source is explicitly allowed so M6 does not modify Engine semantics; all other warnings remain denied.

## Measurements

The evidence records throughput, p50/p99/max latency, process CPU time/utilization, and working-set start/end/delta for M2 generic mapping and the M3 decode/conversion/route-local helper/packetizer path. It also records a real Tokio UDP loopback socket pair with fixed 16-byte datagrams, send/receive/drop/failure counts, and latency, plus a route-local Tokio Mutex<VecDeque> + Notify lock/wakeup probe. The queue probe is clearly labeled because production FrameQueue is private.

## Regression thresholds

- `m2_generic_routes`: PASS (min throughput 100000/s, max p99 50000 ns; observed 7812822.143274137/s, 600 ns)
- `m3_mapobj_packetizer_helper`: PASS (min throughput 500/s, max p99 5000000 ns; observed 9217.323755168421/s, 471600 ns)
- `socket_udp_loopback`: PASS (min throughput 1000/s, max p99 5000000 ns; observed 242751.18004045854/s, 20700 ns)
- `tokio_queue_lock_wakeup`: PASS (min throughput 1000/s, max p99 5000000 ns; observed 4920721.705850191/s, 89300 ns)

A threshold failure or any failed transport/fault case makes the script write `passed: false` and return nonzero. Thresholds are conservative regression guards for this Windows host, not capacity claims.

## Bug-to-test evidence

The harness maps latest-only replacement, send failure counter rollback, fragment interruption rollback, duplicate listener rejection, exit/rebind, UDP loss/failure, and queue lock/wakeup loss to named automated cases in `bug_to_test`.

## Interpretation and limits

This is an isolated benchmark and makes no 100x claim. The fastest improvement order is buffer reuse and reduced per-fragment allocation, then batching while retaining route-local ownership, then comparing production queue lock/wakeup behavior with the primitive probe. `relay-send` flushes each chunk, while this harness prints one JSON line after timing. External-site networking, MTU/loss/ACK/pacing, and unavailable WSL2 Rust remain explicit gaps.
