# DataRelay Environment Validation

Recorded on 2026-12-29 on branch `phase/environment-validation`. This commit adds evidence only. Engine and Studio production sources were not changed.

## Outcome

- WSL2 Ubuntu 24.04.3 was confirmed with user `khan`, UID 1000, and sudo membership. apt installed rustc and cargo 1.75.0 successfully. The apt toolchain could not parse this workspace Cargo.lock v4, so check, test, and build each returned 101 with `lock file version 4 requires -Znext-lockfile-bump`.
- The user-level rustup attempt first reported a transient component conflict. Final WSL verification now shows stable 1.101.0 with rustfmt and clippy available. The M7 worktree passed format, clippy, 36 tests, and build.
- Windows M5 Studio initially downloaded 175 crates and failed with rustc 1.96.0 because `cargo-platform@0.3.5` required rustc 1.97. After repairing the Windows stable toolchain to rustc and cargo 1.101.0, dependency compatibility passed. The only final failure was the missing `studio/src-tauri/icons/icon.ico` required by tauri-build.
- Orin is a Jetson AGX Orin Developer Kit running Ubuntu 20.04.6, L4T 35.4.1, and arm64/aarch64. It has no default route and DNS cannot resolve Ubuntu, NVIDIA, or GitHub hosts. apt update timed out with 124 and git remote lookup returned 128, so Rust installation, clone/fetch, ARM64 builds, and DataRelay process checks were blocked.
- A generic Python TCP loopback on Orin listened at `127.0.0.1:50915`, received `DataRelay-loopback`, and returned 0. This validates only the local TCP stack. It is not a DataRelay check and does not validate the physical `eth0` interface at `192.168.16.32/24`.

## WSL2 Ubuntu evidence

The WSL distribution is `Ubuntu-24.04`, `Ubuntu 24.04.3 LTS`, running as WSL version 2. The default user is `khan` with UID 1000 and groups including `sudo`.

Before installation, rustc and cargo were absent and each version command returned 127. Running `apt-get update` as WSL root returned 0. Running `apt-get install -y rustc cargo` as WSL root returned 0. The installed versions were `rustc 1.75.0` and `cargo 1.75.0`.

The apt toolchain was run in the bullhead worktree. `cargo check --workspace`, `cargo test --workspace`, and `cargo build --workspace` returned 101, 101, and 101 because Cargo 1.75.0 requires `-Znext-lockfile-bump` for Cargo.lock v4.

Final user-toolchain verification on Ubuntu-24.04 reports stable `rustc 1.101.0 (4fe83d837 2026-12-22)`, `cargo 1.101.0 (6b5fa4792 2026-12-16)`, rustfmt 1.12.0, and clippy 0.1.101. In the `arapaima` worktree on `phase/m7-release-ci` at commit `f57dd91`, the following commands all returned 0.

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace       # 36 passed, 0 failed
cargo build --workspace
```

The complete M7 output is in [wsl-m7-validation.log](wsl-m7-validation.log).

## Windows M5 Studio evidence

The clean worktree is `C:/Users/HK/orca/workspaces/DataRelay/cod` on `phase/m5-studio` at commit `015c39d`. The manifest is `studio/src-tauri/Cargo.toml`.

The first check used rustc and cargo 1.96.0 with target `x86_64-pc-windows-msvc`. It downloaded 175 crates.io entries, then returned 101 because `cargo-platform@0.3.5` required rustc 1.97. Cleaning only `cod/studio/src-tauri/target` returned 0. The retry still returned 101 for the same version requirement. The global Cargo registry and cache were not removed.

After the stable toolchain repair, `rustc 1.101.0` and `cargo 1.101.0` were usable. The target was cleaned again with return code 0. The final `cargo check --verbose` returned 101 after compiling dependencies. `cargo-platform@0.3.5` compatibility passed. The remaining error was the tauri-build requirement for `studio/src-tauri/icons/icon.ico`.

Read-only inspection found that `studio/src-tauri/icons/icon.ico` does not exist in the M5 worktree. `studio/src-tauri/tauri.conf.json` has no explicit icon path, while its bundle is active. This is the current PR #5 branch content. No icon was fabricated and no Studio code was changed.

Logs are available in [studio-cargo-check-full.log](studio-cargo-check-full.log), [studio-cargo-check-clean.log](studio-cargo-check-clean.log), and [studio-cargo-check-rust101-summary.log](studio-cargo-check-rust101-summary.log).

## Orin SSH evidence

SSH target `nvidia@192.168.16.32` accepted the user-provided password. The host is `ubuntu`. User `nvidia` has UID 1000 and belongs to sudo, but non-interactive sudo returned 1 because a password is required.

| Item | Result |
| --- | --- |
| Jetson model | Jetson AGX Orin Developer Kit |
| Ubuntu | Ubuntu 20.04.6 LTS |
| L4T | `nvidia-l4t-core 35.4.1-20230801124926` |
| Architecture | arm64/aarch64 |
| eth0 | `192.168.16.32/24` |
| Default route | None |
| rustc and cargo before install | Both absent, version commands returned 127 |
| apt update | Timed out with 124 and reported temporary DNS failures |
| GitHub remote lookup | Returned 128 with `Could not resolve host: github.com` |

`git clone` or `git fetch` could not proceed because DNS and routing were unavailable. To preserve a source-side build attempt without calling it a clone, the source archive was transferred over the authenticated SSH connection and imported at `~/DataRelay-environment-validation`.

On Orin, `cargo build --manifest-path engine/Cargo.toml` and `cargo build --manifest-path tools/Cargo.toml` each returned 127 because cargo was absent. `datarelay-engine --version` and `datarelay-engine --check-config config/thermal-demo.json` each returned 127 because no binary was produced. M4 acceptance and physical NIC traffic were not run.

The independent loopback stdout was `listen_addr=127.0.0.1:50915; received=b'DataRelay-loopback'`, stderr was empty, and the process returned 0. This generic loopback is explicitly excluded from physical NIC and DataRelay acceptance coverage.

## Evidence files

- [environment-validation.json](environment-validation.json) contains structured results and return codes.
- [wsl-m7-validation.log](wsl-m7-validation.log) contains the successful M7 WSL validation output.
- [studio-cargo-check-full.log](studio-cargo-check-full.log) contains the first Windows crates.io download and failure output.
- [studio-cargo-check-clean.log](studio-cargo-check-clean.log) contains the target clean and first retry output.
- [studio-cargo-check-rust101-summary.log](studio-cargo-check-rust101-summary.log) contains the repaired 1.101 toolchain and final Studio result.