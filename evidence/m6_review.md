# M6 performance and fault-injection review

## Reproducibility

`scripts/m6_acceptance.py` was run on Windows x86-64 from `phase/m6-performance`, based on `origin/phase/m3-mapobj-adapter@d973046`. It runs formatting, clippy, the workspace tests, a release build, a WSL2 Rust probe, and the release `m6_benchmark` command. The benchmark fixes the frame counts, three routes, 60 Hz reference frequency, M2 16-byte payload, M3 49,164-byte payload, and 1,400-byte fragments. The benchmark JSON fingerprint is `ff7c362f993c22cc5cb0a13c2b2cba3fafaaba663ecc0ea0907441a2d4d2cfdf`.

## Measurements

The evidence records throughput, frame-operation p50/p99/max latency, process CPU time/utilization, and working-set start/end/delta for M2 generic mapping and the M3 decode/conversion/route-local helper/packetizer path. M2 measures one input frame across all three routes. M3 measures one input frame across all three routes and counts all generated fragments. CPU and working set come from Windows process APIs. The M2 run uses a longer fixed sample count so Windows process-time granularity is visible.

## Fault injection

The harness automatically checks a slow consumer with latest-only replacement, injected send failure, interruption at fragment six, duplicate listener-port rejection through existing validation, and exit/rebind after dropping a local listener. Each case is reported with its observed callback count, counter state, and pass flag. A nonzero benchmark or failed case makes the script write `passed: false` and return nonzero.

## Interpretation and limits

This is an isolated API benchmark. It does not claim end-to-end socket performance or 100x improvement. M2 timing excludes Tokio FrameQueue locking/wakeup and stdout flush. M3 timing excludes a real UDP socket but includes decode, conversion, route-local latest-only helper, packetization, and the send callback. The fastest improvement order is buffer reuse and reduced per-fragment allocation, then batching while retaining route-local ownership, then profiling queue lock/wakeup contention. `relay-send` flushes each chunk, while this harness prints one JSON line after the timed regions. External-site networking, MTU/loss/ACK/pacing, and any unavailable WSL2 Rust toolchain remain explicit gaps.
