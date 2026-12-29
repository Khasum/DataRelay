# Deployment notes

## Windows

Build with `cargo build --release --workspace`. Run
`powershell -ExecutionPolicy Bypass -File scripts/start-m4.ps1` after editing a
site-specific copy of the sanitized configuration. The script checks the
configuration before starting the engine. Record the process output and stop
the previous process before replacing its binary.

## Ubuntu

Build on the target host with `cargo build --release --workspace`, then run
`datarelay-engine --check-config <path>`. Install
`deploy/datarelay-engine.service` under systemd only after confirming the
listener and target addresses. `systemctl stop datarelay-engine` must finish
before a replacement starts. Verify that the old listener ports can be rebound.

## Orin ARM64

The imported environment record contains a historical native Orin Engine
cross-run in `evidence/orin-native-engine-10gbe.json` and a physical-link run in
`evidence/orin-physical-validation.json`. M7 release validation checks their
schema, successful result counts, limitation statements, and every listed raw
artifact. The physical-link run used a Windows Engine with external Python
sender and receiver on Orin, so it is not an Orin Engine deployment result.

The M7 CI matrix does not emulate or rerun Orin. Build natively on the Orin
host for a new release, copy the sanitized configuration, set
`deployment.platform` to `orin-arm64` only for a real target, and capture the
commands, commit SHA, and hardware details in a separate site evidence record.
The imported records do not cover Tauri native execution, current systemd
behavior, or production timing.

WSL2 can inspect files or run a Windows binary through the host. It cannot
replace a fresh Orin run, and the historical physical-link record must retain
its Windows-Engine and external-Python boundaries.
