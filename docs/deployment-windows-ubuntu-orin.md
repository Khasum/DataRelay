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

Build natively on the Orin host or in an equivalent ARM64 environment. The M7
CI matrix does not emulate Orin and does not claim a native Orin build, systemd
behavior, physical NIC reachability, MTU behavior, packet loss, or production
timing. Copy the sanitized configuration, set `deployment.platform` to
`orin-arm64` only for a real target, and capture the commands, commit SHA, and
hardware details in a separate site evidence record.

WSL2 can inspect files or run a Windows binary through the host. It cannot
prove the Orin or physical-network claims above.
