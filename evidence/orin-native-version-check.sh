#!/usr/bin/env bash
set +e
cd /home/nvidia/DataRelay-native
export PATH=/home/nvidia/.local/rust-1.101.0/bin:$PATH
printf 'timestamp=%s\n' "$(date -Is)"
./target/debug/datarelay-engine --version 2>&1; printf 'engine_version_rc=%s\n' "$?"
./target/debug/datarelay-engine --check-config config/thermal-demo.json 2>&1; printf 'engine_check_config_rc=%s\n' "$?"
./target/debug/relay-send --help 2>&1; printf 'relay_send_help_rc=%s\n' "$?"
./target/debug/relay-recv --help 2>&1; printf 'relay_recv_help_rc=%s\n' "$?"