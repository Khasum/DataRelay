# M5 Studio review

## Four review principles

1. **重复代码**  The Rust backend does not copy the Engine validator. It depends on `engine` and calls `load_config`/`validate_config`. The TypeScript validator is deliberately limited to immediate UI feedback and mirrors only schema v1 fields. The authoritative save check remains Rust Engine code.
2. **性能瓶颈**  The editor keeps one reactive configuration tree and renders bounded protocol/input/output/route lists. There is no polling loop, socket listener, or per-keystroke filesystem write. Save serializes only the current JSON once.
3. **隐藏约束**  Existing constraints are surfaced in the UI and tests, including fixed frame bytes, supported integer formats, listener endpoint uniqueness, UDP payload limit, route mapping completeness, `fifo`/`latest-only`, `drop_newest`, and `reject_frame`. `localhost` is explained as the host running Engine, so PC and Orin are not conflated.
4. **兼容性与证据**  The path dependency points at the existing Engine without changing Engine files. M4 fields are omitted and the migration boundary is documented. Evidence records actual commands and does not claim untested Linux, Tauri runtime, MSI, Orin, or ARM behavior.

## Known boundary

On the first check attempt, the Windows toolchain lacked `rustfmt` and `clippy`. `rustup component add rustfmt clippy` completed successfully, after which `cargo fmt --manifest-path studio/src-tauri/Cargo.toml -- --check`, `cargo clippy --manifest-path studio/src-tauri/Cargo.toml --all-targets -- -D warnings`, and `cargo check --manifest-path studio/src-tauri/Cargo.toml` all passed. The existing workspace `cargo test --workspace` passed with 28 Engine tests, and frontend `npm test`, `npm run typecheck`, `npm run build`, and `npm run lint` passed.

## Windows MSI packaging

`npm run tauri build -- --bundles msi` returned 0. The Tauri CLI ran the configured `npm run build`, compiled the release binary, downloaded and hash-validated WiX 3.14.1, and completed `candle` plus `light`. The MSI is `studio/src-tauri/target/release/bundle/msi/DataRelay Studio_0.1.0_x64_en-US.msi`, 2,920,448 bytes, SHA-256 `ADE0739A174758A5B3A5589DE12FD3DB68831D5BB0AE7A4B19A06E3CB0769A1F`. The bundled executable is 8,838,656 bytes with SHA-256 `6DE59E13F2E6CE432E733334FC4C63D975A5A3CC330D5F4D0BEE6F82F23A85CF`.

The MSI was built and hashed on Windows. Installer execution, installed-app launch, WebView2 runtime availability, Linux x86-64 packaging, and Orin/ARM remain untested. npm audit reported 9 dependency advisories from the generated lockfile and was not auto-fixed because that could change the requested Tauri/Vue versions.
