# Orin native Engine 10GbE validation

- Recorded 2026-12-29 on branch phase/environment-validation, source commit cd074c5.
- Production Engine/Studio logic was not modified. This report and raw evidence are test artifacts.
- Orin was a Jetson AGX Orin Developer Kit running Ubuntu 20.04.6, kernel 5.10.120-tegra, arch64.

## Physical interface and path

Orin eth0 was UP,LOWER_UP at 192.168.16.32/24. ethtool eth0 reported Speed: 10000Mb/s, Duplex: Full, auto-negotiation on, link detected yes, and the partner advertised 10000baseT/Full. Sysfs reported speed 10000, duplex ull, MTU 8966. The Windows peer was Marvell AQtion 10Gbit Ethernet at 192.168.16.33, 10 Gbps, Up. Orin had no default IPv4 route and only the ::1 IPv6 route, so all tests used the directly connected peer.

ping -c 100 from Orin to 192.168.16.33 returned 100/100 with 0% loss and 0.677/1.303/1.704 ms min/avg/max. DF jumbo probes from Orin succeeded at payload 8900 and 8938 and failed locally at 8940, 8966, and 8972 with message too long, establishing 8966 bytes as the Orin interface MTU and 8938 bytes as the largest ICMP payload in this direction. A previous Windows-to-Orin 8972-byte probe succeeded, so the path is asymmetric and no bidirectional 9000-byte claim is made.

## Rust and native build

pt-get update was stopped by a 30-second timeout with return code 124 after DNS failures for ports.ubuntu.com and
epo.download.nvidia.com. wget and getent checks to static.rust-lang.org also timed out. Windows curl.exe -I https://static.rust-lang.org/dist/channel-rust-stable.toml returned HTTP 200. Official Rust 1.101.0 arch64-unknown-linux-gnu cargo, rust-std and rustc archives were transferred and their SHA256 values are recorded in evidence/orin-rust-offline-install.log. Each archive contained install.sh and installed successfully to /home/nvidia/.local/rust-1.101.0 with package return codes 0.

The Orin toolchain verified as
ustc 1.101.0 (4fe83d837 2026-12-22), cargo 1.101.0 (6b5fa4792 2026-12-16), host arch64-unknown-linux-gnu, LLVM 23.1.8. An online cargo attempt returned 101 on crates.io DNS. After an offline registry transfer, cargo build --workspace --offline --verbose completed in 11.93 seconds with return code 0. The full build transcript is evidence/orin-native-cargo-build-offline.log.

The Engine CLI accepts --config only. --version and --check-config each returned 2 with unknown argument, so they are recorded as unsupported capability probes rather than passes. Both tools' --help commands returned 0.

## Native Engine tests

The cross configuration binds the Orin Engine to 192.168.16.32:15001 and sends UDP to 192.168.16.33:16001. The Engine reached LISTENING and READY. Windows sent 200 fixed 3-byte 	hermal-demo frames over TCP to the native Orin aarch64 Engine. The Windows receiver got 200/200 transformed 4-byte UDP frames with contiguous sequences 0..199, zero loss and zero CRC errors. Same-host Windows monotonic timestamps gave P50 1343.3 us, P99 2301.5 us, minimum 812.0 us, maximum 2325.6 us. Sender and receiver scripts returned 0. The long-running Engine was forcibly stopped after the run with kill return 0. Its stop wrapper reported wait return 127 because the process had already been reaped, and it has no natural exit code. Engine stderr was empty.

The Orin-local 127.0.0.1 TCP-to-UDP control also processed 200/200, zero loss and zero CRC errors, with P50 662.528 us and P99 1420.864 us. This control is explicitly excluded from physical-link claims.

## 10GbE throughput

iperf3 ran from Windows/WSL 192.168.16.33 to Orin 192.168.16.32, with the server on Orin. Four-stream TCP for 10 seconds returned 0, sent 9.8536 Gbps, received 9.8155 Gbps, and reported one retransmission. UDP used target 8 Gbps and 8900-byte payloads for 10 seconds, returned 0, sent 934,189 packets, lost 0, reported 0% loss, received 6.6526 Gbps and 0.014429 ms jitter. Results are unidirectional and raw JSON/server logs are retained.

## Evidence and limitations

Raw command scripts, stdout/stderr, JSONL frames, Engine logs, MTU probes, iperf3 JSON and build logs are listed in evidence/orin-native-engine-10gbe.json. The initial offline dependency failure and all return codes are preserved. No production logic was changed, no unsupported CLI flag was treated as a pass, and the loopback control was not presented as physical NIC validation.
