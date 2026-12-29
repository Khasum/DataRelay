#!/usr/bin/env bash
set +e
cd /home/nvidia/rust-offline
rm -rf extracted
mkdir extracted
for f in *.tar.xz; do tar -xf "$f" -C extracted; printf 'extract %s rc=%s\n' "$f" "$?"; done
mkdir -p /home/nvidia/.local/rust-1.101.0
for d in extracted/*-1.101.0-aarch64-unknown-linux-gnu; do
  if [ -x "$d/install.sh" ]; then
    (cd "$d" && ./install.sh --prefix=/home/nvidia/.local/rust-1.101.0 --disable-ldconfig)
    printf 'install %s rc=%s\n' "$d" "$?"
  fi
done
export PATH=/home/nvidia/.local/rust-1.101.0/bin:$PATH
rustc --version; printf 'rustc_rc=%s\n' "$?"
cargo --version; printf 'cargo_rc=%s\n' "$?"
rustc -vV; printf 'rustc_vv_rc=%s\n' "$?"