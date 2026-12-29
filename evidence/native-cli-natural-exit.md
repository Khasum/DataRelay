# Native CLI and natural shutdown validation

- Branch `phase/engine-cli-natural-exit`
- Engine source commit `71e8b79fbdc0c758483303e4843aa429850ee71d`
- Target `nvidia@192.168.16.32`, Jetson AGX Orin Developer Kit, Ubuntu 20.04.6, `aarch64-unknown-linux-gnu`
- Production Engine logic was intentionally changed for CLI compatibility and lifecycle shutdown. No Studio logic was changed.

## CLI compatibility

The Engine now preserves `--config`, adds `--version`, adds `--check-config <path>`, and accepts `--run-for-ms <milliseconds>` for bounded lifecycle runs. Rust tests cover argument parsing, version parsing, valid and invalid config-check commands, and exit-code semantics. Windows returned `--version` 0, valid config 0, invalid config 2, and bounded run 0.

On the Orin ARM64 binary, `--version` printed `datarelay-engine 0.1.0` with rc 0. `--check-config config/thermal-demo.json` printed `configuration valid` with rc 0. A malformed `/tmp/orin-invalid-config.json` printed `configuration invalid: configuration rejected` to stderr with rc 2.

## Orin build

The initial offline Rust installation had rustc/cargo but no cargo-fmt or cargo-clippy. Both commands returned 101 and the original log is retained. Official Rust 1.101.0 ARM64 rustfmt and clippy tarballs were downloaded on Windows, SHA256-verified, transferred, and installed offline with package rc 0. After installation, Orin `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo build --workspace` all returned 0. The workspace had 9 tests, all passing.

## Natural shutdown and port release

With `--config config/thermal-demo.json --run-for-ms 400`, the native Orin process printed `LISTENING`, `READY`, and `SHUTDOWN reason=timeout run_for_ms=Some(400)`, then returned rc 0. `ss` showed no listener on `127.0.0.1:15001` after exit. A second process immediately rebound the same port, printed the same lifecycle lines with `Some(100)`, and returned rc 0.

A third process was started without a timeout. After `kill -TERM <pid>`, the signal request returned 0, the Engine printed `SHUTDOWN reason=SIGTERM`, and `wait` returned rc 0. `ss` again showed no listener. `ps` captured the Engine PID, parent PID, and command line. The final tests did not use `kill -9`, `Stop-Process`, or another forced termination, so the return codes are natural shutdown results. Full stdout/stderr and process/port evidence are in `evidence/orin-native-cli-runtime.log`.

## Evidence

- `evidence/native-cli-natural-exit.json` contains structured results and raw-file references.
- `evidence/orin-native-cli-final-build.log` is the successful Orin quality-gate transcript.
- `evidence/orin-native-cli-build-initial.log` and `evidence/orin-native-cli-build-components.log` retain the initial missing-component and corrected-install attempts.
- `evidence/orin-native-cli-windows.log` contains Windows CLI and bounded-run outputs.
