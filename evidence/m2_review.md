# M2 acceptance and review record

Generated on the local Windows x86-64 host. `scripts/m2_acceptance.py` dynamically selected loopback ports, launched independent Engine, relay-send, and relay-recv processes, and wrote the complete command, input, output, return code, and timestamp record to `evidence/m2_acceptance.json`.

| command | result |
| --- | --- |
| `cargo fmt --all -- --check` | exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| `cargo test --workspace` | exit 0, 7 tests passed |
| `cargo build --workspace` | exit 0 |
| `python scripts/m2_acceptance.py` | exit 0, all recorded cases passed |

The acceptance cases cover three parallel routes, one paused route with two continuing, shared UDP input fan-out, duplicate listener rejection before binding, latest-only replacement and FIFO bounds, TCP disconnect residual cleanup with reconnect, and M1 golden-byte regression. `STATUS` snapshots include route id, state, bind and target, counters, queue depth, and last error.

The review checked that endpoint binding happens before task launch, one input socket fans out to independent queues, route queue work does not block other routes, and each regression has an automated test or acceptance case. A live latest-only stress race is intentionally not claimed because deterministic local scheduling would require an artificial delay. MapObj semantic frame-header validation, CRC, time checks, target filtering, quantity limits, zero-fill, application-layer fragmentation, Clock injection, packet-level success accounting, and frame-envelope sequencing remain outside M2 and are listed as uncovered in the JSON evidence.

## WSL2 environment

WSL2 was available as Ubuntu-24.04, version 2. uname -a returned Linux Khan 6.6.87.2-microsoft-standard-WSL2 #1 SMP PREEMPT_DYNAMIC Thu Jun 5 18:30:46 UTC 2025 x86_64 x86_64 x86_64 GNU/Linux. The requested command chain was started in /mnt/c/Users/HK/Downloads/khanProject/DataRelay, but stopped at 
ustc --version with ash: rustc: command not found. WSL2 therefore has no recorded Rust version and could not run cargo fmt --check, clippy, tests, build, or the TCP-to-UDP loopback. Windows results above remain the executed verification, and the WSL2 Rust/runtime checks are explicitly uncovered because installing a toolchain was outside this task.
