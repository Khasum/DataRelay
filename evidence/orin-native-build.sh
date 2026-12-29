#!/usr/bin/env bash
set +e
rm -rf /home/nvidia/DataRelay-native
mkdir -p /home/nvidia/DataRelay-native
tar -xzf /home/nvidia/DataRelay-native-source.tar.gz -C /home/nvidia/DataRelay-native
cd /home/nvidia/DataRelay-native
export PATH=/home/nvidia/.local/rust-1.101.0/bin:$PATH
printf 'timestamp=%s\n' "$(date -Is)"
rustc --version; printf 'rustc_rc=%s\n' "$?"
cargo --version; printf 'cargo_rc=%s\n' "$?"
rustc -vV; printf 'rustc_vv_rc=%s\n' "$?"
cargo build --workspace --verbose
printf 'cargo_build_rc=%s\n' "$?"