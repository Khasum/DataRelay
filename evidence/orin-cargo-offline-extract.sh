#!/usr/bin/env bash
set +e
rm -rf /home/nvidia/.cargo/registry
mkdir -p /home/nvidia/.cargo
tar -xzf /home/nvidia/cargo-registry-offline.tar.gz -C /home/nvidia/.cargo
printf 'cargo_registry_extract_rc=%s\n' "$?"
du -sh /home/nvidia/.cargo/registry