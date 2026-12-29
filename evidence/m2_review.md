# M2 acceptance and review record

Generated on the local Windows x86-64 host. `scripts/m2_acceptance.py` dynamically selected loopback ports, launched independent Engine, relay-send, and relay-recv processes, and wrote the complete command, input, output, return code, and timestamp record to `evidence/m2_acceptance.json`.

| command | result |
| --- | --- |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo test --workspace` | exit 0, 12 engine tests passed |
| `cargo build --workspace` | exit 0 |
| `python scripts/m2_acceptance.py` | exit 0, all recorded cases passed |

The acceptance cases cover three parallel routes, one route paused through the `--pause` CLI while two continue, shared UDP input fan-out, duplicate listener rejection before binding, OS bind failure followed by stop/join and successful rebind, single-active TCP rejection of a second connection, strict latest-only replacement and FIFO bounds, TCP disconnect residual cleanup with reconnect, M1 golden-byte regression, check-config, version compatibility, and the performance baseline. Receiver datagrams are compared byte-for-byte against expected output. Live route cases use a `termination_reason` field. They pass only when the Engine was alive before sending, had no Engine error output, and returned code 1 after the explicit `acceptance_cleanup` terminate and join. A process that exits before cleanup is marked `engine_exited_before_cleanup` and fails. Lifecycle evidence records terminate, wait/join, and socket release on process exit.

The review checked endpoint preflight, strict one-frame latest-only behavior for `max_frames > 1`, variable frame lengths and `max_bytes` boundaries, explicit rejection of unimplemented `backpressure`, UDP fixed-byte limit 65507, separate `frame_sent` and `packet_sent` counters, and independent route queues. MapObj semantic frame-header validation, CRC, time checks, target filtering, quantity limits, zero-fill, application-layer fragmentation, Clock injection, packet-level/frame-level success split, FrameEnvelope sequencing remains outside M2 and is listed as uncovered in the JSON evidence. The live latest-only stress race remains a unit-tested queue property because deterministic local scheduling would require an artificial delay.

## WSL2 environment

WSL2 was available as `Ubuntu-24.04`, version 2. `uname -a` returned `Linux Khan 6.6.87.2-microsoft-standard-WSL2 #1 SMP PREEMPT_DYNAMIC Thu Jun 5 18:30:46 UTC 2025 x86_64 x86_64 x86_64 GNU/Linux`. The requested command chain started in `/mnt/c/Users/HK/Downloads/khanProject/DataRelay`, but stopped at `rustc --version` with `bash: rustc: command not found`. WSL2 therefore has no recorded Rust version and could not run `cargo fmt --check`, clippy, tests, build, or the TCP-to-UDP loopback. Windows results above remain the executed verification, and the WSL2 Rust/runtime checks are explicitly uncovered because installing a toolchain was outside this task.

## Performance baseline

`scripts/m2_performance.py` ran a 10,000-operation FrameQueue benchmark and a 2,048-frame real Engine TCP-to-UDP loopback. FrameQueue p50=0.600 us, p99=0.800 us, throughput=1477672.4 ops/s. End-to-end dispatch and socket latency p50=36.038 ms, p99=69.153 ms, throughput=17949.8 frames/s, CPU=0.171875 s or 6.277% of the 24-logical-CPU host. The measured bottleneck includes per-frame STATUS JSON serialization and stdout flush, which remains enabled for machine-readable M2 snapshots.

## Hosted CI

`.github/workflows/ci.yml` follows the M7 two-OS matrix pattern and runs cargo fmt, clippy with warnings denied, workspace tests, workspace build, and `scripts/m2_acceptance.py` on both `ubuntu-latest` and `windows-latest`. Acceptance accepts only the platform-specific controlled termination codes after explicit cleanup, while spontaneous Engine exits remain failures.
