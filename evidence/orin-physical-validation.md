# Orin Physical Validation

Recorded on 2026-12-29 on `phase/environment-validation`. The test used real Ethernet traffic between Orin `192.168.16.32` and Windows `192.168.16.34`. Engine and Studio production sources were not modified.

## Device and physical link

The SSH target was `nvidia@192.168.16.32`, host `ubuntu`, a Jetson AGX Orin Developer Kit running Ubuntu 20.04.6 LTS, kernel 5.10.120-tegra, architecture aarch64. Orin has no Rust toolchain. `ip`, `ethtool`, `ping`, `ss`, `iperf3 3.7`, and Python 3 are available.

The active Orin interface is `eth0` with `192.168.16.32/24`, state `UP,LOWER_UP`, MTU 8966, ethtool return code 0, speed 2500 Mb/s, full duplex, auto-negotiation on, and link detected yes. The link partner advertised 10/100/1000/2500baseT modes. Orin has no IPv4 default route and only `::1` on IPv6. The connected IPv4 routes are `169.254.0.0/16` and `192.168.16.0/24` on eth0.

The Windows address `192.168.16.34` is on `Ethernet 4`, a Realtek Gaming USB 2.5GbE controller at 2.5 Gbps and MTU 1500. A separate Realtek `Ethernet 3` is up at 1 Gbps but does not hold the tested address. A Marvell AQtion 10G adapter is disconnected at 0 bps and was not tested.

The 100-packet physical ping from Orin eth0 to Windows returned 0 with 100 received and 0% loss. RTT was 0.384 ms minimum, 5.832 ms average, and 56.847 ms maximum. Windows DF ping with a 1472-byte payload returned 0 with no loss. DF ping with an 8972-byte payload returned 1 and reported `Packet needs to be fragmented but DF set` for all packets. The effective path MTU is therefore 1500 even though Orin eth0 is configured at 8966.

## iperf3 scope

The direct Orin command was `iperf3 -c 192.168.16.34 -p 5201 -t 5 -J`. It returned 1 with `error - unable to connect to server: Connection refused` because no Windows iperf3 server was listening at that time.

The coordinator supplied separate physical measurements for the same Orin to Windows path. Four TCP streams for 10 seconds measured approximately 1.293 Gbps. A UDP target of 1 Gbps for 10 seconds sent 20,832 datagrams with 0 loss and approximately 995.6 Mbps received. The raw output for those coordinator-run measurements is not in this checkout, so they are labeled as supplied measurements rather than locally reproduced values. No 1 Gbps or disconnected 10 Gbps result is claimed.

## Real DataRelay Engine timing run

The Windows Engine was built from commit `48827a6` with `cargo +stable build --workspace --verbose`, return code 0. The test-only config is [orin-physical-config.json](orin-physical-config.json).

```text
TCP input   192.168.16.34:15001
UDP output  192.168.16.32:16001
Input      fixed 3-byte thermal-demo frame
Output     4 bytes, sensor u16le and centi_c i16le
Transform  id -> sensor, deci_c * 10 -> centi_c
```

The direction was Orin Python sender over eth0 to the Windows DataRelay Engine, followed by the Engine UDP output over eth0 to an Orin Python receiver. The Orin sender and receiver are explicitly external Python processes because Orin has no rustc or cargo. This is a physical-link test through a real Windows Engine, not an Orin Engine test.

The sender emitted 200 frames at 3 bytes each, sequence 0 through 199, at 98.7633 frames per second and returned 0. The Windows Engine reported `LISTENING tcp=192.168.16.34:15001 udp_target=192.168.16.32:16001`, accepted 200 frames, and was forcibly stopped after the sender completed. The Engine is a long-running listener, so it has no natural exit code in this run. The Stop-Process command returned 0.

The Orin receiver bound `192.168.16.32:16001`, received 200 of 200 frames, and returned 0. All sequences 0 through 199 were present with no loss. CRC32 was calculated over each transformed four-byte UDP frame and compared with the expected transformed bytes. CRC bad count was 0.

Latency uses monotonic timestamps from sender and receiver on the same Orin host. The measured end-to-end values are P50 1242.096 microseconds, P99 1876.33184 microseconds, minimum 287.296 microseconds, and maximum 2104.96 microseconds. The analysis includes every matched sequence in [orin-physical-datrelay-analysis.json](orin-physical-datrelay-analysis.json).

An earlier receiver-only probe timed out with 0 frames and return code 0 because the Engine and sender had not started. That result is explicitly excluded from the pass result and is preserved in [orin-receiver-initial-zero.log](orin-receiver-initial-zero.log).

## Raw evidence

- [orin-physical-validation-remote.sh](orin-physical-validation-remote.sh) contains the noninteractive SSH command set.
- [windows-physical-mtu.log](windows-physical-mtu.log) contains Windows adapter, link speed, and DF MTU probes.
- [orin-physical-validation-raw.log](orin-physical-validation-raw.log) contains device, interface, ethtool, route, MTU, ping, and direct iperf3 output with return codes.
- [orin-physical-validation-build.log](orin-physical-validation-build.log) contains the Windows Engine build output.
- [orin-engine.stdout.log](orin-engine.stdout.log) and [orin-engine.stderr.log](orin-engine.stderr.log) contain the real Engine process output.
- [orin-sender.stdout.log](orin-sender.stdout.log), [orin-sender.stderr.log](orin-sender.stderr.log), and [orin-sender.jsonl](orin-sender.jsonl) contain sender output and send timestamps.
- [orin-receiver.stdout.log](orin-receiver.stdout.log), [orin-receiver.stderr.log](orin-receiver.stderr.log), and [orin-receiver.jsonl](orin-receiver.jsonl) contain receiver output and receive timestamps.
- [orin-physical-datrelay-analysis.json](orin-physical-datrelay-analysis.json) contains sequence, CRC, loss, and latency calculations.
- [orin-datarelay-sender.py](orin-datarelay-sender.py) and [orin-datarelay-receiver.py](orin-datarelay-receiver.py) are the external test processes.
- [tcp_send.py](tcp_send.py), [tcp_recv.py](tcp_recv.py), [udp_send.py](udp_send.py), and [udp_recv.py](udp_recv.py) are equivalent throughput helpers. They were prepared for a local fallback, while the coordinator-supplied iperf3 measurements remain clearly labeled.

## Limits

Orin did not run a Rust Engine. The physical path was tested through the Windows Engine with explicit external Python sender and receiver processes. The Windows Engine was forcibly stopped after 200 frames, so no natural Engine exit code exists. The direct iperf3 attempt was refused, and the higher-level TCP and UDP figures are retained as coordinator-supplied measurements without claiming local reproduction.