#!/usr/bin/env bash
set +e
cd /home/nvidia/DataRelay-native
export PATH=/home/nvidia/.local/rust-1.101.0/bin:$PATH
export CARGO_NET_OFFLINE=true
printf 'timestamp=%s\n' "$(date -Is)"
rustc --version; printf 'rustc_rc=%s\n' "$?"
cargo --version; printf 'cargo_rc=%s\n' "$?"
rustc -vV; printf 'rustc_vv_rc=%s\n' "$?"
cargo build --workspace --offline --verbose
printf 'cargo_build_offline_rc=%s\n' "$?"