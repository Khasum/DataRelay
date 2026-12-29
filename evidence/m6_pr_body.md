# M6 performance and fault-injection

- Branch: `phase/m6-performance`
- Base: `origin/phase/m3-mapobj-adapter@d973046`
- Benchmark source commit: `85544cff25050932ed778c245308d68661b31968`
- Benchmark source fingerprint: `bd127d361ddfc7a456403074d4aacfb1824c9f5c9acf5ab1a18bf681555abd72`
- Acceptance passed: `True`

## Regression thresholds

- `m2_generic_routes`: PASS (throughput 6708970.452575965, p99 800 ns)
- `m3_mapobj_packetizer_helper`: PASS (throughput 9156.421436505178, p99 462600 ns)
- `socket_udp_loopback`: PASS (throughput 243724.10431391664, p99 23600 ns)
- `tokio_queue_lock_wakeup`: PASS (throughput 5799903.334944418, p99 72400 ns)

The fingerprint is generated from the current benchmark source files and the commit that last changed `tools/src/bin/m6_benchmark.rs`. The acceptance script asserts that this value matches evidence, benchmark output, and this PR body. The benchmark reports real Windows x86-64 loopback UDP and Tokio Mutex/Notify queue-probe measurements. It makes no 100x claim.
