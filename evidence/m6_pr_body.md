# M6 performance and fault-injection

- Branch: `phase/m6-performance`
- Base: `origin/phase/m3-mapobj-adapter@c7d5f23`
- Benchmark source commit: `b55dc82699eef0460125f1cccb00a8229e40cc94`
- Benchmark source fingerprint: `22316fab4ec72e06452170578f991bca48f6ba241de84cccf8d561d0e0e8ebf0`
- Acceptance passed: `True`

## Regression thresholds

- `m2_generic_routes`: PASS (throughput 7338806.180090226, p99 700 ns)
- `m3_mapobj_packetizer_helper`: PASS (throughput 9054.469424440076, p99 475100 ns)
- `socket_udp_loopback`: PASS (throughput 234876.55931937994, p99 18300 ns)
- `tokio_queue_lock_wakeup`: PASS (throughput 5198555.956678701, p99 102100 ns)

The fingerprint is generated from the current benchmark source files and the commit that last changed `tools/src/bin/m6_benchmark.rs`. The acceptance script asserts that this value matches evidence, benchmark output, and this PR body. The benchmark reports real Windows x86-64 loopback UDP and Tokio Mutex/Notify queue-probe measurements. It makes no 100x claim.
