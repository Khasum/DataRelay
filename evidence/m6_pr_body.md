# M6 performance and fault-injection

- Branch: `phase/m6-performance`
- Base: `origin/phase/m3-mapobj-adapter@c7d5f23`
- Benchmark source commit: `cfda3b9fb69f5f640e53075afebd4e437640f25b`
- Benchmark source fingerprint: `4242b1818f1b46633c277220b6bfb891e72f26a569db17b2f8b3c6aa9facd58e`
- Acceptance passed: `True`

## Regression thresholds

- `m2_generic_routes`: PASS (throughput 7812822.143274137, p99 600 ns)
- `m3_mapobj_packetizer_helper`: PASS (throughput 9217.323755168421, p99 471600 ns)
- `socket_udp_loopback`: PASS (throughput 242751.18004045854, p99 20700 ns)
- `tokio_queue_lock_wakeup`: PASS (throughput 4920721.705850191, p99 89300 ns)

The fingerprint is generated from the current benchmark source files and the commit that last changed `tools/src/bin/m6_benchmark.rs`. The acceptance script asserts that this value matches evidence, benchmark output, and this PR body. The benchmark reports real Windows x86-64 loopback UDP and Tokio Mutex/Notify queue-probe measurements. It makes no 100x claim.
