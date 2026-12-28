# M4 runtime deployment

`config/m4-three-link-sanitized.json` is a sanitized three-route MapObj example. It has separate PC and Orin localhost scopes and uses unique loopback ports. MapObj inputs use `mode: mapobj_tcp_listen`, `adapter: mapobj`, and a zero fixed framing value because the 64-byte MapObj header carries the frame length. FVUss outputs use `mode: fvuss_udp_send`, `adapter: mapobj-fvuss`, and a route-local `latest-only` queue.

The engine preflights every active UDP output socket and binds every input before it prints `READY`. A bind or target failure returns non-zero without `READY`, and sockets are dropped during error return. `STATUS` JSON reports `frame_sent` only after all 36 FVUss datagrams complete and `packet_sent` once per successful datagram. TCP header errors close only the current MapObj connection. Semantic-invalid frames are dropped after consuming their declared frame boundary, so the next frame on that connection is still decoded. Each MapObj input permits one active TCP connection. Each route owns its queue and packetizer counter.

On Windows use `powershell -ExecutionPolicy Bypass -File scripts/start-m4.ps1`. The script runs `--check-config` before launching. On Ubuntu Orin ARM64 build natively with `cargo build --release --workspace`, copy or edit the sanitized config for the site addresses, then install `deploy/datarelay-engine.service` under systemd. `systemctl stop datarelay-engine` sends SIGTERM and waits for the configured join timeout. Confirm the old process has exited and that its listener ports can be rebound before starting a replacement.

WSL2 without Rust can run the checked-in Windows binary through the host, run `python scripts/m4_acceptance.py` after a Windows build, and inspect configuration and evidence. It cannot prove an Orin ARM64 build, native systemd behavior, physical NIC reachability, MTU, packet loss, or production timing. Those boundaries are recorded in `evidence/m4_acceptance.json`.

Rollback is a stopped-process operation. Save the current evidence and config, stop the service or process, check that all ports are free, switch the checkout to the previous release tag or `phase/m3-mapobj-adapter@d973046`, run `cargo build --workspace` where Rust is available, run `--check-config`, and start the previous binary. Do not merge the M4 PR while review is open.

Measured acceptance records exact fragment count, datagram sizes, sequence continuity, packet counters, hashes, process output, and exit codes. No performance multiplier is claimed without a benchmark.
