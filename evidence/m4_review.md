# M4 runtime deployment review

Base commit `d973046`, implementation commit `0669b2df2fbafbd6bf116a7945ca7055a28fc61a`. `scripts/m4_acceptance.py` starts independent engine, sender, and receiver processes. It waits for real LISTENING and READY lines, checks READY ordering, compares all 36 captured FVUss datagrams byte-for-byte after accounting for the runtime send timestamp, checks sequence 1..36 and counters 0..35, and records stdout, stderr, exit codes, hashes, and receiver elapsed time in `m4_acceptance.json`.

The process cases cover valid MapObj input, semantic-invalid followed by valid on one connection, bad header connection close followed by reconnect, single-active TCP with a held half-frame, bind failure with no READY and immediate rebind, process exit port release, route-local three-link fan-out, and the existing M2 acceptance. M4 counts frame_sent only after all fragments succeed and packet_sent per datagram. No unbenchmarked speedup claim is made.

Known boundaries are listed in the evidence JSON. Windows acceptance uses process termination and a post-exit bind check. Orin ARM64/Ubuntu and WSL2 without Rust remain build-validation boundaries documented in the deployment files.
