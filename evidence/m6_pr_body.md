# M6 performance and fault-injection

- Branch: `phase/m6-performance`
- Base: `origin/phase/m3-mapobj-adapter@d973046`
- Benchmark source commit: `85544cff25050932ed778c245308d68661b31968`
- Benchmark source fingerprint: `ad9a382e08035b0ebaaeb3de97e6cd45ec246b512174e6ef0b275b6712443078`
- Acceptance passed: `True`

## Regression thresholds

- `m2_generic_routes`: PASS (throughput 7964249.369496925, p99 400 ns)
- `m3_mapobj_packetizer_helper`: PASS (throughput 9326.021387157603, p99 484300 ns)
- `socket_udp_loopback`: PASS (throughput 252645.76256912667, p99 21300 ns)
- `tokio_queue_lock_wakeup`: PASS (throughput 5602240.896358543, p99 78000 ns)

The fingerprint is generated from the current benchmark source files and the commit that last changed `tools/src/bin/m6_benchmark.rs`. The acceptance script asserts that this value matches evidence, benchmark output, and this PR body. The benchmark reports real Windows x86-64 loopback UDP and Tokio Mutex/Notify queue-probe measurements. It makes no 100x claim.
