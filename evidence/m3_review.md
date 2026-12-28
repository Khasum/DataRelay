# M3 MapObj adapter review

The adapter is isolated in `engine/src/mapobj.rs`. It preserves the legacy `push` Result signature while `push_report` and `push_events` expose accumulated events plus header error and connection-closed state. It decodes a fixed 64-byte TCP header, preserves `FrameEnvelope` boundaries and separate sample/send times, validates CRC/length/packet numbering, converts explicit MapObj fields to a fixed 49,164-byte FVUss payload, and packetizes one complete frame per route without interleaving. Header failures are connection-fatal. Semantic-invalid frames are reported as drop events so the decoder can continue with the next frame.

The frozen vector and `docs/mapobj-golden.json` hashes plus the Rust-produced SHA-256 are recorded in `m3_acceptance.json`. The Rust golden test compares all 36 datagrams byte-for-byte against the checked-in vectors. Automated Rust tests cover segmented reads, both error classes, filtering, limits, zero-fill, fragmentation, latest-only A/B/C behavior, send failure, and route isolation. `scripts/m2_acceptance.py` covers thermal-demo regression, CLI compatibility, bind failure, and rebind.

Uncovered items are real site networking, MTU/loss/timing/peer ACK validation, Studio, and plugin-style mappings. No performance redesign was attempted.
