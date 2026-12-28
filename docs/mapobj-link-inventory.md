# mapobj_datatransfer link inventory

Scope is limited to source, configuration, and tests that implement the three data paths. No captured business payload is copied. Endpoints below are configured/default endpoints. Whether a process actually binds or reaches an endpoint is marked separately.

## Evidence labels

- `confirmed_from_source` is directly supported by the cited symbol or configuration key.
- `inferred` combines control flow from source but has no dedicated runtime proof here.
- `needs_runtime_validation` needs a live host, network, peer, timing, or packet-capture check.
- `missing` is not defined by the inspected source.

## Link summary

| Link ID | Direction and transport | Default endpoints | Source basis | Status |
|---|---|---|---|---|
| `MAPOBJ_TCP_TO_SUPPLIER_UDP` | TCP input -> FVUssObj UDP output | listen `0.0.0.0:19003`; source bind `172.20.3.23:0` -> `172.20.3.3:11018` | `MapObjBridgeRuntime::prepare/start`, `MapObjDataReceiver::readMapObjFrame`, `convertToFvUssPayload`, `encodeSupplierUdpPacket`; `config/mapobj_udp_bridge_config.txt` | endpoints `confirmed_from_source`, active binding `needs_runtime_validation` |
| `RADAR_RAW_TCP_TO_RADARFRAME_TCP` | raw radar TCP input -> 0x23 RadarFrame TCP output, with optional raw fan-out | listen `0.0.0.0:7031` -> `127.0.0.1:19002`; optional targets from `raw_forward.targets` | `RadarBridgeRuntime::prepare/start`, `readRadarFrame`, `RadarDataProcessor::process`, `RadarframeForwarder::run`; `config/radar_frame_bridge_config.txt` | protocol/queue `confirmed_from_source`, reachability `needs_runtime_validation` |
| `REFLOC_UDP_TO_POSE_TCP` | 144-byte RefLoc UDP -> 140-byte Pose 0x22 TCP | listen `0.0.0.0:11018` -> `127.0.0.1:19001` | `BridgeRuntime::handle_sample`, `refloc::decode_datagram`, `PoseFrameBuilder::build`, `PoseTcpClient::run`; `config/pose_data_bridge_config.txt` | protocol `confirmed_from_source`, peer `needs_runtime_validation` |

### Link partition and one confirmation question

The source has three independent runtimes matching the three primary IDs above. The pose runtime also has an optional `inspvasa.enabled` side branch, RefLoc UDP -> INSPVASA ASCII TCP, default listen `0.0.0.0:2000`, up to 8 clients. It is recorded below as a side branch, not a fourth primary link. The owner only needs to confirm whether this optional branch should become a fourth DataRelay migration route.

## 1. MAPOBJ_TCP_TO_SUPPLIER_UDP

### 1.1 Endpoints, framing, lifecycle

| Item | Result | Evidence | Status |
|---|---|---|---|
| Input binding | TCP server `0.0.0.0:19003`, `max_objects=10000` | `MapObjReceiverConfig`, `MapObjBridgeRuntime::prepare`, `config/mapobj_udp_bridge_config.txt` | `confirmed_from_source` |
| Output binding | UDP socket binds `172.20.3.23:0`; `sendto` target `172.20.3.3:11018`; port 0 is an OS-selected ephemeral source port | `UdpSender::open/send`, `SupplierUdpConfig`, `supplier_udp.*` keys | `confirmed_from_source` |
| Active interface and route | Not checked on a live host | ? | `needs_runtime_validation` |
| TCP framing | `readExact` reads a 64-byte `FrameHeader64`, then exactly `packet_data_length-64` payload bytes. TCP split/coalescing is handled by `readExact` | `readMapObjFrame` | `confirmed_from_source` |
| TCP fragments/reassembly | Header requires `packet_no=0,total_packet_count=1`; no multi-header reassembly. One connection can carry multiple complete frames. Only one active input connection is allowed | `decode_frame_header`, `MapObjDataReceiver::run` | `confirmed_from_source` |
| Send failure | UDP has no retry or ACK. A failed fragment aborts the current frame, and the next frame starts at sequence 1 | `FvUssObjForwarder::processLatestOnce` | `confirmed_from_source` |
| Queue/overwrite | `latest_` stores one converted payload. A new submit replaces the pending payload and increments `overwritten` | `FvUssObjForwarder::submit/requestStop` | `confirmed_from_source` |

### 1.2 TCP input fields

`FrameHeader64` is little-endian. Header CRC is CRC-32/ISO-HDLC over bytes `[0,36)`, stored at offset 36.

| Offset | Type | Field | Rule | Status |
|---:|---|---|---|---|
| 0 | u64 LE | `header_flag` | `0x55AA55AA55AA55AA` | `confirmed_from_source` |
| 8 | u32 LE | `frame_id` | Must equal payload offset 8 | `confirmed_from_source` |
| 12 | u8 | `header_version` | Must be 0 | `confirmed_from_source` |
| 13 | u8 | `data_type` | MapObj must be `0x24` | `confirmed_from_source` |
| 14 | u8 | `chip_id` | Preserved internally, no value restriction | `confirmed_from_source` |
| 16 | u64 LE | `timestamp_ns` | Must equal payload offset 0 and be <= `INT64_MAX` | `confirmed_from_source` |
| 24/28 | u32 LE | `packet_data_length` / `total_data_length` | Equal and equal to `64 + 16 + 44*object_count` | `confirmed_from_source` |
| 32/34 | u16 LE | `packet_no` / `total_packet_count` | Must be `0/1` | `confirmed_from_source` |
| 36 | u32 LE | `header_crc32` | CRC over header bytes 0..35 | `confirmed_from_source` |
| 40..63 | 24 bytes | reserved | All zero | `confirmed_from_source` |

The payload prefix is 16 bytes, little-endian `timestamp_ns:u64 @0`, `frame_id:u32 @8`, and `object_count:u32 @12`. Each object is 44 bytes. Fields are `id,cfd,height_type,obj_type,err_x,err_y:u32` at offsets 0/4/8/12/16/20, `x1,y1,x2,y2:i32` at 24/28/32/36, and `state:u32` at 40. Input coordinates are centimeters. This is `parseMapObjPayload`, `confirmed_from_source`.

### 1.3 FVUssObj UDP output

| Offset | Type | Field | Rule | Status |
|---:|---|---|---|---|
| 0 | u16 LE | object count | At most 2048 slots | `confirmed_from_source` |
| 2 + 24*i | u16 LE | id | Input `id<=65535`, otherwise skip object | `confirmed_from_source` |
| +2/+3 | u8/u8 | cfd / height_type | Each `<=255`, otherwise skip object | `confirmed_from_source` |
| +4 | u16 LE | obj_type | `<=65535`, otherwise skip object | `confirmed_from_source` |
| +6 | u16 LE | orientation | `atan2(y2-y1,x2-x1)`, hundredths of a degree, wrapped to 0..359.99; zero length gives 0 | `confirmed_from_source` |
| +8/+10 | u16 LE | err_x / err_y | Each `<=65535`, otherwise skip object | `confirmed_from_source` |
| +12 | u32 LE | state | Original value | `confirmed_from_source` |
| +16/+18/+20/+22 | i16 LE | x1/y1/x2/y2 | centimeters * 10 to millimeters, converted value must fit i16 | `confirmed_from_source` |
| 49154 | u64 LE | timestamp | input time plus `tai_utc_offset_seconds`, default +37 s; overflow invalidates conversion | `confirmed_from_source` |
| 49162 | u16 LE | struct length | Fixed 49164 | `confirmed_from_source` |

The payload is always 49164 bytes. UDP has a 26-byte protocol header and a 1400-byte maximum fragment payload, so the source emits 36 fragments. Fragments 1..35 normally carry 1400 payload bytes (1428-byte datagrams), and fragment 36 carries 164 payload bytes (192-byte datagram). Header fields are magic `u16=0x55AA @0`, version `u8=1 @2`, `msg_type=u8=2 @3`, reserved `u16=0 @4`, send timestamp `u64 @6`, counter `u32 @14`, fragment payload length `u32 @18`, sequence index `u16 @22`, and sequence total `u16=36 @24`. CRC16-CCITT-FALSE covers header plus payload and is stored as the final two little-endian bytes. The source increments the counter for each datagram, including fragments of the same frame. Layout and bounds are `confirmed_from_source`; MTU, loss, and receiver reassembly are `needs_runtime_validation`.

## 2. RADAR_RAW_TCP_TO_RADARFRAME_TCP

### 2.1 Endpoints and lifecycle

| Item | Result | Evidence | Status |
|---|---|---|---|
| Input | One active TCP server at `0.0.0.0:7031`; new connections are rejected while one is active | `RadarDataReceiver::open/run`, config | `confirmed_from_source` |
| Main output | TCP client `127.0.0.1:19002`, connect timeout 5 s, reconnect backoff 1 s..30 s with 20% jitter, queue capacity 4 | `RadarForwardConfig`, `RadarframeForwarder::run`, config | `confirmed_from_source` |
| Raw side output | `raw_forward.enabled=false` by default. When enabled, each raw packet is copied to up to four targets. Example targets `192.168.1.101..104:8001` are configuration values, not observed peers | `RadarBridgeRuntime::prepare`, config | `confirmed_from_source` |
| Queue behavior | Full queue drops oldest. A successful connection clears stale queued frames. Connect or write failure clears queue and reconnects | `RadarframeForwarder::enqueueShared/run`, `BoundedQueue::pushDropOldest` | `confirmed_from_source` |
| Actual link | No live peer, NIC, MTU, timing, or loss test was run | ? | `needs_runtime_validation` |

### 2.2 Raw TCP packet and SAR reassembly rules

- Legacy RV/RTK header is 16 bytes. `header_flag` is u64 LE `0x55AA55AA55AA55AA`, `payload_length` is signed i32 BE at offset 8, and `data_type` at offset 13 is `0x87` (RV) or `0x10` (RTK/discard). Payload is non-negative and <=64 MiB. RTK `0x10` is exactly 96 bytes, with timestamp u64 LE at payload offset 0, and is consumed rather than sent as point-cloud output. Source basis `raw_radar_header.*` and `readPacket`, status `confirmed_from_source`.
- SAR header is 48 bytes. Multi-byte fields are read big-endian. Fields are `frame_id:u32 @8`, `data_type @13` (`0x25` fixed or single-packet discard `0x10`), `chip_id @14`, `timestamp_ns:u64 @16`, `packet_data_length:u32 @24`, `total_data_length:u32 @28`, `packet_no:u16 @32`, `total_packet_count:u16 @34`, `header_crc32:u32 @36`. CRC32 covers bytes 0..35 and reserved bytes 40..47 must be zero. Status `confirmed_from_source`.
- SAR starts at `packet_no=0` and reads 1..N-1 in order. Frame ID, total packet count, total length, and remaining-length checks must match. Interleaved RTK `0x10` packets update RTK time without adding point payload. Timeout, peer close, out-of-order, or length failure returns partial/bad length and no complete output. Status `confirmed_from_source`.
- Total payload must be 32-byte aligned and within `max_rv_points*32` and `max_frame_bytes-16`. Defaults are `max_rv_points=100000` and `max_frame_bytes=3200016`. Status `confirmed_from_source`.

### 2.3 Point fields and 0x23 output

| Input | Fields and conversion | Status |
|---|---|---|
| RV `0x87` | Every 32-byte point has eight f32 LE values x,y,z,power,cohen,velocity,ratio,corr. All must be finite. Logical/output order is strength=power,x,y,z,velocity,cohen,ratio,corr | `confirmed_from_source` |
| SAR `0x25` | 32-byte little-endian bit fields. Missing valid bit or mantissa skips a point. Nonzero high 28 tail bits reject the frame. strength=`log2(mantissa)+2*exponent`; cohen/corr/ratio divide by 131072; signed24 x/y/z divide by 16384; velocity divides by 131072; axis mapping is x,z,y | `confirmed_from_source` |
| XY `0x21` | 20-byte records must be aligned. They are counted and dropped, with no 0x23 output | `confirmed_from_source` |
| Output payload | 16-byte prefix: timestamp u64 LE @0, generated frame_id u32 LE @8, point_count u32 LE @12. Each point is 32 bytes f32 LE in order strength,x,y,z,velocity,cohen,ratio,corr. FrameHeader64 is 64 bytes, data type `0x23`, chip_id copied, lengths `64+payload`, header CRC32 over bytes 0..35 | `confirmed_from_source` |

The source does not define protocol ACK, retry confirmation, duplicate suppression, or timestamp sorting for Radar/MapObj. These are `missing`. Actual real-time behavior remains `needs_runtime_validation`.

## 3. REFLOC_UDP_TO_POSE_TCP

### 3.1 Endpoints and lifecycle

| Item | Result | Evidence | Status |
|---|---|---|---|
| UDP input | `0.0.0.0:11018`, receive buffer 262144, max saved datagram 4096. Empty `allowed_source_address` means no address filter; set value enables IPv4 filtering | `ReceiverConfig`, `ref_loc_receiver.cpp`, config | `confirmed_from_source` |
| Datagram boundary | Each datagram must be exactly 144 bytes. There is no cross-datagram reassembly. Oversized datagrams are recorded as truncated; short or invalid datagrams are rejected | `decode_datagram`, `Receiver::start` | `confirmed_from_source` |
| TCP output | Numeric IPv4 target `127.0.0.1:19001`, connect 3 s, reconnect 1 s, write 1 s, send buffer 262144, queue 100 | `PoseTcpClient::validate_config/run`, config | `confirmed_from_source` |
| Failure/queue | Submit while disconnected drops immediately. A connected full queue drops oldest. Send failure disconnects and clears queue, then retries every 1 s. No protocol ACK | `PoseTcpClient::submit/disconnect/run` | `confirmed_from_source` |
| Actual send | Presence of a 19001 peer and delivery/timing were not tested | ? | `needs_runtime_validation` |

### 3.2 144-byte RefLoc UDP

Header is 26 bytes, payload 116 bytes, CRC 2 bytes, all little-endian.

| Offset | Type | Field | Rule | Status |
|---:|---|---|---|---|
| 0 | u16 LE | magic | `0x55AA` | `confirmed_from_source` |
| 2/3 | u8/u8 | version / message type | `1 / 1` | `confirmed_from_source` |
| 4 | u16 LE | reserved | 0 | `confirmed_from_source` |
| 6 | u64 LE | sender timestamp | Raw scale retained for optional `/dev/ptp0` discipline | `confirmed_from_source` |
| 14 | u32 LE | input counter | Zero-extended to Pose payload u64 | `confirmed_from_source` |
| 18 | u32 LE | payload length | 116 | `confirmed_from_source` |
| 22/24 | u16 LE | sequence index/total | `1/1`, no fragmentation | `confirmed_from_source` |
| 26 + 0..95 | 12 x f64 LE | x,y,z,roll,pitch,yaw,speed,acceleration x/y/z,angular velocity x/y/z | With valid status, position, orientation, speed must be finite | `confirmed_from_source` |
| 130 | u32 LE | status | 0..3 (`uninitialized/valid/invalid/sensor_error`) | `confirmed_from_source` |
| 134 | u64 LE | sample timestamp PTP ns | Output timestamp subtracts TAI-UTC offset | `confirmed_from_source` |
| 142 | u16 LE | CRC16 | CCITT-FALSE over bytes 0..141 | `confirmed_from_source` |

### 3.3 140-byte Pose 0x22 TCP output

`PoseFrameBuilder` emits one fixed 140-byte frame per accepted sample, with frame_id starting at 0 and increasing. FrameHeader64 is little-endian, data type `0x22`, chip_id default 255, packet fields `0/1`, lengths 140, and header CRC32 over bytes 0..35.

| Payload offset | Type | Field | Source/conversion | Status |
|---:|---|---|---|---|
| 0 | f64 LE | timestamp_seconds | `(sample_timestamp_ptp_ns-offset)/1e9`, saturating at 0 | `confirmed_from_source` |
| 8 | u64 LE | timestamp_ptp_ns | Same subtraction, default 37 s and configurable | `confirmed_from_source` |
| 16 | u64 LE | input_counter | RefLoc u32 zero-extended | `confirmed_from_source` |
| 24 | u32 LE | status | RefLoc status | `confirmed_from_source` |
| 28/36/44 | f64 LE | x_m/y_m/z_m | meters, unchanged | `confirmed_from_source` |
| 52/60/68 | f64 LE | roll/pitch/yaw | radians, unchanged | `confirmed_from_source` |

Acceleration and angular-velocity values are validated/retained in the RefLoc sample but are not encoded in `PoseData`. They must not be claimed as Pose output fields, status `confirmed_from_source`. Output ACK, duplicate sends, and timestamp sorting are not defined, status `missing`.

### 3.4 Optional INSPVASA side branch

When `inspvasa.enabled=true`, the same RefLoc sample is converted to ASCII `%INSPVASA` and broadcast by a TCP server at default `0.0.0.0:2000`, up to 8 clients, each queue 100, drop-oldest on overflow. Source basis `BridgeRuntime::start/handle_sample` and `InspvasaTcpServer`, status `confirmed_from_source`. Whether to migrate it as a fourth DataRelay link is the owner confirmation item above.

## Sanitized test vectors

`docs/mapobj-test-vectors.json` contains synthetic byte vectors for all three links. Cases cover single frame, empty list, negative values, over-limit, half frame, multiple frames, bad CRC, SAR fragments, and queue boundaries. Timestamps, counters, frame IDs, and CRCs are fixed in the JSON. Long structural placeholders state that only length/layout is retained.

## DataRelay migration guidance

| Link | Current M1 mapping | M2 / protocol-plugin needs |
|---|---|---|
| MapObj TCP -> Supplier UDP | Reuse M1 TCP listener lifecycle, integer codec, and UDP sink abstraction. M1 fixed framing cannot represent this input | TCP 64-byte header + length framing, CRC32/CRC16, MapObj -> FVUssObj units/filtering, 36 UDP fragments, latest-only overwrite. Suggested plugin `mapobj_fvuss_protocol` |
| Radar raw TCP -> RadarFrame TCP | Reuse M1 TCP listener/client lifecycle concepts | Raw 16/48-byte dual headers, SAR ordered reassembly, RV/SAR/XY routing, f32 and bit-field decoding, 0x23 encoding, optional fan-out, drop-oldest/reconnect-clear/backoff. Suggested plugin `radar_raw_and_frame_protocol` |
| RefLoc UDP -> Pose TCP | M1 lacks UDP input, TCP output, and f64 fields, so direct configuration is not possible | 144-byte UDP validation, CRC16, f64, Pose 0x22, reconnect and depth-100 queue. Optional INSPVASA needs TCP broadcast, CRLF framing, and multi-client queues. Suggested plugins `refloc_pose_protocol` and `inspvasa_protocol` |

All three share an input -> conversion -> output lifecycle, but shared-input fan-out, concurrent links, fragmentation/reassembly, and queue policies require explicit M2 modeling. They should not be hidden behind M1 single-route `fixed_bytes` configuration.

## Open items and checks

- Open items are live IP binding, port occupancy, peers, MTU/loss, time synchronization, real frequency, P99, and the protocol ACK/retry/dedup/time-order rules not defined in source.
- Ran `python -m json.tool docs/mapobj-test-vectors.json` and a Python schema check for required vector keys and CSV shape. No mapobj source files were changed.
- Not run: mapobj CMake/CTest, Orin/ARM64 build, live network, three-link concurrency, MTU/reassembly, and PTP runtime checks. No publish, push, or PR was started.
