# M4 runtime deployment review

Base commit `b50abad`, implementation commit `3fe827cf1a07f920d4355242a48c7ccfafa086bd`. The acceptance now creates an independent config for each of the three actual route IDs and starts separate engine, sender, and receiver processes for each. Every route captures 36 FVUss datagrams and compares every byte after using the runtime send timestamp, recording sequence continuity, packet counters, SHA-256, process tree, stdout, stderr, exit code, and port state.

Shutdown uses one wait path for ctrl-c, Unix SIGTERM, and deterministic timeout. It notifies the shared shutdown object, drains and joins every registered task, aborts only a task that exceeds the join timeout, and prints SHUTDOWN_COMPLETE joined=true. Acceptance proves graceful timeout exit code zero and immediate TCP port rebind. Scope validation rejects bogus localhost_scope values and route input/output scope mismatches, with Rust tests and a check-config negative case. The linked `m4_performance.json` records p50/p99 latency and Engine CPU seconds for all three routes from twenty measured frames after three warmups.

M2 and M3 regressions remain part of the final command set. No performance multiplier is claimed without a benchmark.
