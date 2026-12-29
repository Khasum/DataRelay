//! M3 MapObj TCP-to-FVUss UDP protocol adapter.
//!
//! The adapter deliberately keeps transport framing, protocol semantics, domain
//! conversion, and packetization separate. Generic M2 field mappings never enter
//! this module.

#[cfg(test)]
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::f64::consts::PI;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAPOBJ_HEADER_BYTES: usize = 64;
pub const MAPOBJ_PREFIX_BYTES: usize = 16;
pub const MAPOBJ_OBJECT_BYTES: usize = 44;
pub const MAPOBJ_DEFAULT_MAX_OBJECTS: usize = 10_000;
pub const MAPOBJ_MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
pub const FVUSS_SLOTS: usize = 2_048;
pub const FVUSS_OBJECT_BYTES: usize = 24;
pub const FVUSS_PAYLOAD_BYTES: usize = 49_164;
pub const FVUSS_FRAGMENT_PAYLOAD_BYTES: usize = 1_400;
pub const FVUSS_FRAGMENT_HEADER_BYTES: usize = 26;
pub const FVUSS_FRAGMENT_CRC_BYTES: usize = 2;
pub const FVUSS_FRAGMENT_COUNT: usize = 36;

const MAPOBJ_MAGIC: u64 = 0x55AA55AA55AA55AA;
const MAPOBJ_DATA_TYPE: u8 = 0x24;
const FVUSS_MAGIC: u16 = 0x55AA;

#[cfg(test)]
thread_local! {
    static PARSE_CALLS: Cell<usize> = const { Cell::new(0) };
}

/// A clock is injected so a send timestamp can never be confused with the
/// sample timestamp carried by a MapObj frame.
pub trait Clock: Send + Sync {
    fn now_ns(&self) -> u64;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ns(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos().min(u64::MAX as u128) as u64)
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FixedClock(pub u64);

impl Clock for FixedClock {
    fn now_ns(&self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendClockMetadata {
    pub send_timestamp_ns: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameEnvelope {
    /// Complete input frame, including the 64-byte MapObj header.
    pub raw_frame: Vec<u8>,
    pub frame_id: u32,
    pub sample_timestamp_ns: u64,
    pub send_clock: SendClockMetadata,
}

impl FrameEnvelope {
    pub fn frame_boundary_len(&self) -> usize {
        self.raw_frame.len()
    }

    pub fn send_timestamp_ns(&self) -> u64 {
        self.send_clock.send_timestamp_ns
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapObjHeader {
    pub frame_id: u32,
    pub header_version: u8,
    pub data_type: u8,
    pub chip_id: u8,
    pub timestamp_ns: u64,
    pub packet_data_length: u32,
    pub total_data_length: u32,
    pub packet_no: u16,
    pub total_packet_count: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderDecodeError {
    Truncated {
        actual: usize,
    },
    BadMagic {
        actual: u64,
    },
    UnsupportedVersion {
        actual: u8,
    },
    UnsupportedDataType {
        actual: u8,
    },
    NonZeroReserved,
    HeaderCrcMismatch {
        expected: u32,
        actual: u32,
    },
    LengthMismatch {
        packet: u32,
        total: u32,
    },
    InvalidLength {
        length: u32,
    },
    InvalidPacketNumber {
        packet_no: u16,
        total_packet_count: u16,
    },
}

impl std::fmt::Display for HeaderDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "bad MapObj frame header: {self:?}")
    }
}

impl std::error::Error for HeaderDecodeError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticError {
    TruncatedPayload { expected: usize, actual: usize },
    TimestampOutOfRange { timestamp_ns: u64 },
    TimestampMismatch { header: u64, payload: u64 },
    FrameIdMismatch { header: u32, payload: u32 },
    ObjectCountExceedsLimit { count: u32, max: usize },
    PayloadLengthMismatch { declared: usize, expected: usize },
}

impl std::fmt::Display for SemanticError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "semantic-invalid MapObj frame: {self:?}")
    }
}

impl std::error::Error for SemanticError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    Header(HeaderDecodeError),
    Semantic(SemanticError),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Header(error) => error.fmt(f),
            Self::Semantic(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for DecodeError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapObj {
    pub timestamp_ns: u64,
    pub frame_id: u32,
    pub objects: Vec<MapObjObject>,
}

pub type MapObjFrame = MapObj;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapObjObject {
    pub id: u32,
    pub cfd: u32,
    pub height_type: u32,
    pub obj_type: u32,
    pub err_x: u32,
    pub err_y: u32,
    pub x1_cm: i32,
    pub y1_cm: i32,
    pub x2_cm: i32,
    pub y2_cm: i32,
    pub state: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapObjConversionConfig {
    pub max_objects: usize,
    pub tai_utc_offset_seconds: i64,
    pub max_output_slots: usize,
}

impl Default for MapObjConversionConfig {
    fn default() -> Self {
        Self {
            max_objects: MAPOBJ_DEFAULT_MAX_OBJECTS,
            tai_utc_offset_seconds: 37,
            max_output_slots: FVUSS_SLOTS,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedMapObj {
    pub envelope: FrameEnvelope,
    pub mapobj: MapObj,
    pub payload: Vec<u8>,
    pub accepted_objects: usize,
    pub filtered_objects: usize,
}

/// Decode and validate the fixed 64-byte MapObj header. Header failures are
/// connection-fatal because no safe frame boundary can be established.
pub fn decode_mapobj_header(bytes: &[u8]) -> Result<MapObjHeader, HeaderDecodeError> {
    if bytes.len() < MAPOBJ_HEADER_BYTES {
        return Err(HeaderDecodeError::Truncated {
            actual: bytes.len(),
        });
    }
    let header = &bytes[..MAPOBJ_HEADER_BYTES];
    let magic = u64::from_le_bytes(header[0..8].try_into().unwrap());
    if magic != MAPOBJ_MAGIC {
        return Err(HeaderDecodeError::BadMagic { actual: magic });
    }
    let frame_id = u32::from_le_bytes(header[8..12].try_into().unwrap());
    let header_version = header[12];
    if header_version != 0 {
        return Err(HeaderDecodeError::UnsupportedVersion {
            actual: header_version,
        });
    }
    let data_type = header[13];
    if data_type != MAPOBJ_DATA_TYPE {
        return Err(HeaderDecodeError::UnsupportedDataType { actual: data_type });
    }
    let chip_id = header[14];
    if header[15] != 0 || header[40..64].iter().any(|x| *x != 0) {
        return Err(HeaderDecodeError::NonZeroReserved);
    }
    let timestamp_ns = u64::from_le_bytes(header[16..24].try_into().unwrap());
    let packet_data_length = u32::from_le_bytes(header[24..28].try_into().unwrap());
    let total_data_length = u32::from_le_bytes(header[28..32].try_into().unwrap());
    if packet_data_length != total_data_length {
        return Err(HeaderDecodeError::LengthMismatch {
            packet: packet_data_length,
            total: total_data_length,
        });
    }
    if (packet_data_length as usize) < MAPOBJ_HEADER_BYTES + MAPOBJ_PREFIX_BYTES
        || (packet_data_length as usize) > MAPOBJ_MAX_FRAME_BYTES
    {
        return Err(HeaderDecodeError::InvalidLength {
            length: packet_data_length,
        });
    }
    let packet_no = u16::from_le_bytes(header[32..34].try_into().unwrap());
    let total_packet_count = u16::from_le_bytes(header[34..36].try_into().unwrap());
    if packet_no != 0 || total_packet_count != 1 {
        return Err(HeaderDecodeError::InvalidPacketNumber {
            packet_no,
            total_packet_count,
        });
    }
    let expected_crc = crc32_iso_hdlc(&header[..36]);
    let actual_crc = u32::from_le_bytes(header[36..40].try_into().unwrap());
    if expected_crc != actual_crc {
        return Err(HeaderDecodeError::HeaderCrcMismatch {
            expected: expected_crc,
            actual: actual_crc,
        });
    }
    Ok(MapObjHeader {
        frame_id,
        header_version,
        data_type,
        chip_id,
        timestamp_ns,
        packet_data_length,
        total_data_length,
        packet_no,
        total_packet_count,
    })
}

#[allow(clippy::chunks_exact_to_as_chunks)]
fn parse_mapobj_payload(
    frame: &[u8],
    header: MapObjHeader,
    max_objects: usize,
) -> Result<MapObj, SemanticError> {
    #[cfg(test)]
    PARSE_CALLS.with(|calls| calls.set(calls.get() + 1));
    if frame.len() < MAPOBJ_HEADER_BYTES + MAPOBJ_PREFIX_BYTES {
        return Err(SemanticError::TruncatedPayload {
            expected: MAPOBJ_HEADER_BYTES + MAPOBJ_PREFIX_BYTES,
            actual: frame.len(),
        });
    }
    let payload = &frame[MAPOBJ_HEADER_BYTES..];
    let timestamp_ns = u64::from_le_bytes(payload[0..8].try_into().unwrap());
    let frame_id = u32::from_le_bytes(payload[8..12].try_into().unwrap());
    let count = u32::from_le_bytes(payload[12..16].try_into().unwrap());
    if header.timestamp_ns > i64::MAX as u64 {
        return Err(SemanticError::TimestampOutOfRange {
            timestamp_ns: header.timestamp_ns,
        });
    }
    if timestamp_ns > i64::MAX as u64 {
        return Err(SemanticError::TimestampOutOfRange { timestamp_ns });
    }
    if timestamp_ns != header.timestamp_ns {
        return Err(SemanticError::TimestampMismatch {
            header: header.timestamp_ns,
            payload: timestamp_ns,
        });
    }
    if frame_id != header.frame_id {
        return Err(SemanticError::FrameIdMismatch {
            header: header.frame_id,
            payload: frame_id,
        });
    }
    let count_usize = count as usize;
    if count_usize > max_objects {
        return Err(SemanticError::ObjectCountExceedsLimit {
            count,
            max: max_objects,
        });
    }
    let expected = MAPOBJ_HEADER_BYTES
        .checked_add(MAPOBJ_PREFIX_BYTES)
        .and_then(|n| n.checked_add(MAPOBJ_OBJECT_BYTES.checked_mul(count_usize)?))
        .ok_or(SemanticError::PayloadLengthMismatch {
            declared: header.packet_data_length as usize,
            expected: usize::MAX,
        })?;
    if header.packet_data_length as usize != expected || frame.len() != expected {
        return Err(SemanticError::PayloadLengthMismatch {
            declared: header.packet_data_length as usize,
            expected,
        });
    }
    let mut objects = Vec::with_capacity(count_usize);
    for chunk in payload[MAPOBJ_PREFIX_BYTES..].chunks(MAPOBJ_OBJECT_BYTES) {
        objects.push(MapObjObject {
            id: u32::from_le_bytes(chunk[0..4].try_into().unwrap()),
            cfd: u32::from_le_bytes(chunk[4..8].try_into().unwrap()),
            height_type: u32::from_le_bytes(chunk[8..12].try_into().unwrap()),
            obj_type: u32::from_le_bytes(chunk[12..16].try_into().unwrap()),
            err_x: u32::from_le_bytes(chunk[16..20].try_into().unwrap()),
            err_y: u32::from_le_bytes(chunk[20..24].try_into().unwrap()),
            x1_cm: i32::from_le_bytes(chunk[24..28].try_into().unwrap()),
            y1_cm: i32::from_le_bytes(chunk[28..32].try_into().unwrap()),
            x2_cm: i32::from_le_bytes(chunk[32..36].try_into().unwrap()),
            y2_cm: i32::from_le_bytes(chunk[36..40].try_into().unwrap()),
            state: u32::from_le_bytes(chunk[40..44].try_into().unwrap()),
        });
    }
    Ok(MapObj {
        timestamp_ns,
        frame_id,
        objects,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ParsedFrameCacheKey {
    len: usize,
    hash: u64,
    frame_id: u32,
    sample_timestamp_ns: u64,
}

static PARSED_FRAME_CACHE: OnceLock<Mutex<HashMap<ParsedFrameCacheKey, VecDeque<Arc<MapObj>>>>> =
    OnceLock::new();

fn parsed_frame_cache() -> &'static Mutex<HashMap<ParsedFrameCacheKey, VecDeque<Arc<MapObj>>>> {
    PARSED_FRAME_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn parsed_frame_cache_key(
    frame: &[u8],
    frame_id: u32,
    sample_timestamp_ns: u64,
) -> ParsedFrameCacheKey {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    frame.hash(&mut hasher);
    ParsedFrameCacheKey {
        len: frame.len(),
        hash: hasher.finish(),
        frame_id,
        sample_timestamp_ns,
    }
}

fn cache_parsed_mapobj(frame: &[u8], mapobj: Arc<MapObj>) {
    let key = parsed_frame_cache_key(frame, mapobj.frame_id, mapobj.timestamp_ns);
    let mut cache = parsed_frame_cache()
        .lock()
        .expect("MapObj parse cache poisoned");
    let entries = cache.entry(key).or_default();
    entries.push_back(mapobj);
    while entries.len() > 16 {
        entries.pop_front();
    }
    while cache.len() > 128 {
        let Some(oldest_key) = cache.keys().next().copied() else {
            break;
        };
        cache.remove(&oldest_key);
    }
}

fn take_cached_mapobj(envelope: &FrameEnvelope) -> Option<Arc<MapObj>> {
    let key = parsed_frame_cache_key(
        &envelope.raw_frame,
        envelope.frame_id,
        envelope.sample_timestamp_ns,
    );
    let mut cache = parsed_frame_cache()
        .lock()
        .expect("MapObj parse cache poisoned");
    let entries = cache.get_mut(&key)?;
    let mapobj = entries.pop_front();
    if entries.is_empty() {
        cache.remove(&key);
    }
    mapobj
}

fn parse_legacy_envelope(
    envelope: &FrameEnvelope,
    max_objects: usize,
) -> Result<MapObj, SemanticError> {
    let packet_data_length = u32::try_from(envelope.raw_frame.len()).map_err(|_| {
        SemanticError::PayloadLengthMismatch {
            declared: envelope.raw_frame.len(),
            expected: usize::MAX,
        }
    })?;
    let header = MapObjHeader {
        frame_id: envelope.frame_id,
        header_version: 0,
        data_type: MAPOBJ_DATA_TYPE,
        chip_id: 0,
        timestamp_ns: envelope.sample_timestamp_ns,
        packet_data_length,
        total_data_length: packet_data_length,
        packet_no: 0,
        total_packet_count: 1,
    };
    parse_mapobj_payload(&envelope.raw_frame, header, max_objects)
}

pub fn decode_mapobj_frame(
    bytes: &[u8],
    clock: &dyn Clock,
    max_objects: usize,
) -> Result<FrameEnvelope, DecodeError> {
    let header = decode_mapobj_header(bytes).map_err(DecodeError::Header)?;
    if bytes.len() < header.packet_data_length as usize {
        return Err(DecodeError::Semantic(SemanticError::TruncatedPayload {
            expected: header.packet_data_length as usize,
            actual: bytes.len(),
        }));
    }
    let frame = &bytes[..header.packet_data_length as usize];
    let mapobj = parse_mapobj_payload(frame, header, max_objects).map_err(DecodeError::Semantic)?;
    cache_parsed_mapobj(frame, Arc::new(mapobj));
    Ok(FrameEnvelope {
        raw_frame: frame.to_vec(),
        frame_id: header.frame_id,
        sample_timestamp_ns: header.timestamp_ns,
        send_clock: SendClockMetadata {
            send_timestamp_ns: clock.now_ns(),
        },
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TcpDecodeEvent {
    Frame(FrameEnvelope),
    SemanticInvalid(SemanticError),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TcpPushResult {
    pub events: Vec<TcpDecodeEvent>,
    pub header_error: Option<HeaderDecodeError>,
    pub connection_closed: bool,
}

impl TcpPushResult {
    pub fn has_header_error(&self) -> bool {
        self.header_error.is_some()
    }

    pub fn unwrap(self) -> Vec<TcpDecodeEvent> {
        assert!(
            self.header_error.is_none(),
            "MapObj TCP push contained a fatal header error"
        );
        self.events
    }
}

/// Incremental decoder for a single TCP connection. `push` accepts arbitrary
/// segmented/coalesced reads. Header errors are returned to the caller so it can
/// close this connection. Semantic errors consume exactly one declared frame and
/// allow the next frame on the same connection to proceed.
pub struct MapObjTcpDecoder {
    pending: Vec<u8>,
    clock: Arc<dyn Clock>,
    max_objects: usize,
    closed: bool,
    terminal_header_error: Option<HeaderDecodeError>,
}

impl std::fmt::Debug for MapObjTcpDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapObjTcpDecoder")
            .field("pending", &self.pending.len())
            .field("max_objects", &self.max_objects)
            .finish()
    }
}

impl MapObjTcpDecoder {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self::with_max_objects(clock, MAPOBJ_DEFAULT_MAX_OBJECTS)
    }

    pub fn with_max_objects(clock: Arc<dyn Clock>, max_objects: usize) -> Self {
        Self {
            pending: Vec::new(),
            clock,
            max_objects,
            closed: false,
            terminal_header_error: None,
        }
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Legacy API retained for M2 callers. A fatal header still returns `Err`.
    /// Call `push_report` when events produced before that header must be read.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<TcpDecodeEvent>, HeaderDecodeError> {
        let result = self.push_report(bytes);
        match result.header_error {
            Some(error) => Err(error),
            None => Ok(result.events),
        }
    }

    /// Explicit event/report API. It preserves all events produced while
    /// consuming one input, including valid frames before a fatal header.
    pub fn push_report(&mut self, bytes: &[u8]) -> TcpPushResult {
        if self.closed {
            return TcpPushResult {
                header_error: self.terminal_header_error.clone(),
                connection_closed: true,
                ..TcpPushResult::default()
            };
        }
        self.pending.extend_from_slice(bytes);
        let mut result = TcpPushResult::default();
        loop {
            if self.pending.len() < MAPOBJ_HEADER_BYTES {
                break;
            }
            let header = match decode_mapobj_header(&self.pending[..MAPOBJ_HEADER_BYTES]) {
                Ok(header) => header,
                Err(error) => {
                    self.pending.clear();
                    self.closed = true;
                    self.terminal_header_error = Some(error.clone());
                    result.header_error = Some(error);
                    result.connection_closed = true;
                    break;
                }
            };
            let frame_len = header.packet_data_length as usize;
            if self.pending.len() < frame_len {
                break;
            }
            let frame = self.pending[..frame_len].to_vec();
            self.pending.drain(..frame_len);
            match decode_mapobj_frame(&frame, self.clock.as_ref(), self.max_objects) {
                Ok(envelope) => result.events.push(TcpDecodeEvent::Frame(envelope)),
                Err(DecodeError::Semantic(error)) => {
                    result.events.push(TcpDecodeEvent::SemanticInvalid(error))
                }
                Err(DecodeError::Header(error)) => {
                    self.pending.clear();
                    self.closed = true;
                    self.terminal_header_error = Some(error.clone());
                    result.header_error = Some(error);
                    result.connection_closed = true;
                    break;
                }
            }
        }
        result
    }

    pub fn push_events(&mut self, bytes: &[u8]) -> TcpPushResult {
        self.push_report(bytes)
    }

    pub fn push_checked(&mut self, bytes: &[u8]) -> Result<Vec<TcpDecodeEvent>, HeaderDecodeError> {
        self.push(bytes)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FvUssObject {
    pub id: u16,
    pub cfd: u8,
    pub height_type: u8,
    pub obj_type: u16,
    pub orientation: u16,
    pub err_x: u16,
    pub err_y: u16,
    pub state: u32,
    pub x1_mm: i16,
    pub y1_mm: i16,
    pub x2_mm: i16,
    pub y2_mm: i16,
}

fn cm_to_mm(value: i32) -> Option<i16> {
    value.checked_mul(10).and_then(|mm| i16::try_from(mm).ok())
}

fn orientation_hundredths(object: &MapObjObject) -> u16 {
    let dx = (object.x2_cm as f64) - (object.x1_cm as f64);
    let dy = (object.y2_cm as f64) - (object.y1_cm as f64);
    if dx == 0.0 && dy == 0.0 {
        return 0;
    }
    let mut degrees = dy.atan2(dx) * 180.0 / PI;
    if degrees < 0.0 {
        degrees += 360.0;
    }
    if degrees >= 360.0 {
        degrees -= 360.0;
    }
    (degrees * 100.0).round().min(35_999.0) as u16
}

fn filter_object(object: &MapObjObject) -> Option<FvUssObject> {
    Some(FvUssObject {
        id: u16::try_from(object.id).ok()?,
        cfd: u8::try_from(object.cfd).ok()?,
        height_type: u8::try_from(object.height_type).ok()?,
        obj_type: u16::try_from(object.obj_type).ok()?,
        orientation: orientation_hundredths(object),
        err_x: u16::try_from(object.err_x).ok()?,
        err_y: u16::try_from(object.err_y).ok()?,
        state: object.state,
        x1_mm: cm_to_mm(object.x1_cm)?,
        y1_mm: cm_to_mm(object.y1_cm)?,
        x2_mm: cm_to_mm(object.x2_cm)?,
        y2_mm: cm_to_mm(object.y2_cm)?,
    })
}

fn encode_fvuss_object(out: &mut [u8], object: &FvUssObject) {
    out[0..2].copy_from_slice(&object.id.to_le_bytes());
    out[2] = object.cfd;
    out[3] = object.height_type;
    out[4..6].copy_from_slice(&object.obj_type.to_le_bytes());
    out[6..8].copy_from_slice(&object.orientation.to_le_bytes());
    out[8..10].copy_from_slice(&object.err_x.to_le_bytes());
    out[10..12].copy_from_slice(&object.err_y.to_le_bytes());
    out[12..16].copy_from_slice(&object.state.to_le_bytes());
    out[16..18].copy_from_slice(&object.x1_mm.to_le_bytes());
    out[18..20].copy_from_slice(&object.y1_mm.to_le_bytes());
    out[20..22].copy_from_slice(&object.x2_mm.to_le_bytes());
    out[22..24].copy_from_slice(&object.y2_mm.to_le_bytes());
}

/// Convert one semantically valid MapObj frame. Every output is fixed-size and
/// zero-filled before filtered objects are written into the first available
/// slots. The explicit order is validation, filtering, quantity limit, zero-fill,
/// and packetization.
pub fn convert_mapobj(
    envelope: FrameEnvelope,
    config: MapObjConversionConfig,
) -> Result<ConvertedMapObj, SemanticError> {
    let mapobj = match take_cached_mapobj(&envelope) {
        Some(mapobj) => mapobj.as_ref().clone(),
        None => parse_legacy_envelope(&envelope, config.max_objects)?,
    };
    if mapobj.objects.len() > config.max_objects {
        return Err(SemanticError::ObjectCountExceedsLimit {
            count: mapobj.objects.len() as u32,
            max: config.max_objects,
        });
    }
    // Validate output time before filtering so processing order is explicit.
    // Domain time is sampled from the input. The injected send clock remains in
    // the envelope and is intentionally not used as the sample timestamp.
    let offset_ns = (config.tai_utc_offset_seconds as i128) * 1_000_000_000i128;
    let output_timestamp_i128 = (mapobj.timestamp_ns as i128) + offset_ns;
    if !(0..=u64::MAX as i128).contains(&output_timestamp_i128) {
        return Err(SemanticError::TimestampOutOfRange {
            timestamp_ns: mapobj.timestamp_ns,
        });
    }
    let output_timestamp = output_timestamp_i128 as u64;
    let mut filtered = Vec::with_capacity(mapobj.objects.len());
    for object in &mapobj.objects {
        if let Some(object) = filter_object(object) {
            filtered.push(object);
        }
    }
    let filtered_objects = mapobj.objects.len().saturating_sub(filtered.len());
    let output_slots = config.max_output_slots.min(FVUSS_SLOTS);
    let accepted_objects = filtered.len().min(output_slots);
    filtered.truncate(output_slots);
    let mut payload = vec![0u8; FVUSS_PAYLOAD_BYTES];
    payload[0..2].copy_from_slice(&(accepted_objects as u16).to_le_bytes());
    for (index, object) in filtered.iter().enumerate() {
        let start = 2 + index * FVUSS_OBJECT_BYTES;
        encode_fvuss_object(&mut payload[start..start + FVUSS_OBJECT_BYTES], object);
    }
    payload[49_154..49_162].copy_from_slice(&output_timestamp.to_le_bytes());
    payload[49_162..49_164].copy_from_slice(&(FVUSS_PAYLOAD_BYTES as u16).to_le_bytes());
    Ok(ConvertedMapObj {
        envelope,
        mapobj,
        payload,
        accepted_objects,
        filtered_objects,
    })
}

pub fn convert_mapobj_frame(
    envelope: FrameEnvelope,
    config: MapObjConversionConfig,
) -> Result<ConvertedMapObj, SemanticError> {
    convert_mapobj(envelope, config)
}

pub fn crc32_iso_hdlc(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub fn crc16_ccitt_false(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for byte in bytes {
        crc ^= (*byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FvUssDatagram {
    pub route_id: String,
    pub counter: u32,
    pub sequence: u16,
    pub total: u16,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct MapObjPacketizer {
    route_id: String,
    next_counter: u32,
}

impl MapObjPacketizer {
    pub fn new(route_id: impl Into<String>) -> Self {
        Self {
            route_id: route_id.into(),
            next_counter: 0,
        }
    }

    pub fn route_id(&self) -> &str {
        &self.route_id
    }

    pub fn next_counter(&self) -> u32 {
        self.next_counter
    }

    pub fn restore_after_sent(&mut self, start: u32, sent: usize) {
        self.next_counter = start.wrapping_add(sent as u32);
    }

    pub fn packetize(&mut self, frame: &ConvertedMapObj) -> Vec<FvUssDatagram> {
        let total = frame.payload.len().div_ceil(FVUSS_FRAGMENT_PAYLOAD_BYTES) as u16;
        let mut packets = Vec::with_capacity(total as usize);
        for (index, chunk) in frame
            .payload
            .chunks(FVUSS_FRAGMENT_PAYLOAD_BYTES)
            .enumerate()
        {
            let counter = self.next_counter;
            self.next_counter = self.next_counter.wrapping_add(1);
            let sequence = index as u16 + 1;
            let mut datagram =
                vec![0u8; FVUSS_FRAGMENT_HEADER_BYTES + chunk.len() + FVUSS_FRAGMENT_CRC_BYTES];
            datagram[0..2].copy_from_slice(&FVUSS_MAGIC.to_le_bytes());
            datagram[2] = 1;
            datagram[3] = 2;
            datagram[4..6].copy_from_slice(&0u16.to_le_bytes());
            datagram[6..14].copy_from_slice(&frame.envelope.send_timestamp_ns().to_le_bytes());
            datagram[14..18].copy_from_slice(&counter.to_le_bytes());
            datagram[18..22].copy_from_slice(&(chunk.len() as u32).to_le_bytes());
            datagram[22..24].copy_from_slice(&sequence.to_le_bytes());
            datagram[24..26].copy_from_slice(&total.to_le_bytes());
            datagram[26..26 + chunk.len()].copy_from_slice(chunk);
            let crc = crc16_ccitt_false(&datagram[..26 + chunk.len()]);
            datagram[26 + chunk.len()..].copy_from_slice(&crc.to_le_bytes());
            packets.push(FvUssDatagram {
                route_id: self.route_id.clone(),
                counter,
                sequence,
                total,
                bytes: datagram,
            });
        }
        packets
    }

    pub fn packetize_with_clock(
        &mut self,
        frame: &ConvertedMapObj,
        clock: &dyn Clock,
    ) -> Vec<FvUssDatagram> {
        let mut frame = frame.clone();
        frame.envelope.send_clock.send_timestamp_ns = clock.now_ns();
        self.packetize(&frame)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueOutcome {
    Accepted,
    Replaced,
}

/// A route-local queue stores complete converted frames. A frame is removed
/// only when sending starts, so latest-only cannot replace a frame mid-send.
#[derive(Debug)]
pub struct LatestOnlyFrames {
    pending: Option<ConvertedMapObj>,
    sending: bool,
}

impl Default for LatestOnlyFrames {
    fn default() -> Self {
        Self::new()
    }
}

impl LatestOnlyFrames {
    pub fn new() -> Self {
        Self {
            pending: None,
            sending: false,
        }
    }

    pub fn submit(&mut self, frame: ConvertedMapObj) -> QueueOutcome {
        let outcome = if self.pending.is_some() {
            QueueOutcome::Replaced
        } else {
            QueueOutcome::Accepted
        };
        self.pending = Some(frame);
        outcome
    }

    pub fn begin_send(&mut self) -> Option<ConvertedMapObj> {
        if self.sending {
            return None;
        }
        self.sending = true;
        self.pending.take()
    }

    pub fn finish_send(&mut self) {
        self.sending = false;
    }

    pub fn abort_send(&mut self) {
        self.sending = false;
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn pending_frame_id(&self) -> Option<u32> {
        self.pending.as_ref().map(|frame| frame.envelope.frame_id)
    }

    pub fn sending(&self) -> bool {
        self.sending
    }
}

/// Send one complete frame atomically from the packetizer's perspective. The
/// callback is called in sequence order and a failure stops the current frame,
/// leaving only an as-yet-unstarted latest frame in the queue.
pub fn send_latest_only<F>(
    queue: &mut LatestOnlyFrames,
    packetizer: &mut MapObjPacketizer,
    send: F,
) -> Result<Option<usize>, String>
where
    F: FnMut(&FvUssDatagram) -> Result<(), String>,
{
    let Some(frame) = queue.begin_send() else {
        return Ok(None);
    };
    send_started_frame(queue, packetizer, frame, send)
}

/// Send a frame that has already been removed from the pending slot by
/// `begin_send`. This is useful for connection implementations that need to
/// keep accepting/replacing pending frames while the current frame is in
/// flight.
pub fn send_started_frame<F>(
    queue: &mut LatestOnlyFrames,
    packetizer: &mut MapObjPacketizer,
    frame: ConvertedMapObj,
    send: F,
) -> Result<Option<usize>, String>
where
    F: FnMut(&FvUssDatagram) -> Result<(), String>,
{
    let counter_start = packetizer.next_counter;
    let packets = packetizer.packetize(&frame);
    let mut sent = 0usize;
    let mut send = send;
    for packet in &packets {
        if let Err(error) = send(packet) {
            packetizer.restore_after_sent(counter_start, sent);
            queue.abort_send();
            return Err(error);
        }
        sent += 1;
    }
    queue.finish_send();
    Ok(Some(sent))
}

/// Route-scoped M3 state. Each instance owns both the latest-only frame queue
/// and packetizer counter, so two RuntimeRoute instances cannot share sequence
/// numbers or an in-flight fragment group.
#[derive(Debug)]
pub struct MapObjRuntimeRoute {
    pub route_id: String,
    pub queue: LatestOnlyFrames,
    pub packetizer: MapObjPacketizer,
}

impl MapObjRuntimeRoute {
    pub fn new(route_id: impl Into<String>) -> Self {
        let route_id = route_id.into();
        Self {
            packetizer: MapObjPacketizer::new(route_id.clone()),
            queue: LatestOnlyFrames::new(),
            route_id,
        }
    }

    pub fn submit(&mut self, frame: ConvertedMapObj) -> QueueOutcome {
        self.queue.submit(frame)
    }

    pub fn send_next<F>(&mut self, send: F) -> Result<Option<usize>, String>
    where
        F: FnMut(&FvUssDatagram) -> Result<(), String>,
    {
        send_latest_only(&mut self.queue, &mut self.packetizer, send)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::sync::Arc;

    fn fixture() -> Vec<u8> {
        let vectors: serde_json::Value =
            serde_json::from_str(include_str!("../../docs/mapobj-test-vectors.json")).unwrap();
        let hex = vectors["cases"][0]["raw_input"]["bytes_hex"]
            .as_str()
            .unwrap();
        (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn fixture_header_and_segmented_decode() {
        let mut decoder = MapObjTcpDecoder::new(Arc::new(FixedClock(99)));
        let frame = fixture();
        let mut events = Vec::new();
        for chunk in frame.chunks(7) {
            events.extend(decoder.push(chunk).unwrap());
        }
        assert_eq!(events.len(), 1);
        let TcpDecodeEvent::Frame(envelope) = &events[0] else {
            panic!()
        };
        assert_eq!(envelope.sample_timestamp_ns, 1_700_000_000_000_000_000);
        assert_eq!(envelope.send_timestamp_ns(), 99);
    }

    #[test]
    fn packetizer_has_route_local_counters_and_golden_sizes() {
        let envelope = decode_mapobj_frame(&fixture(), &FixedClock(7), 10_000).unwrap();
        let converted = convert_mapobj(envelope, MapObjConversionConfig::default()).unwrap();
        let mut a = MapObjPacketizer::new("a");
        let mut b = MapObjPacketizer::new("b");
        let pa = a.packetize(&converted);
        let pb = b.packetize(&converted);
        assert_eq!(pa.len(), 36);
        assert_eq!(pa[0].bytes.len(), 1428);
        assert_eq!(pa.last().unwrap().bytes.len(), 192);
        assert_eq!(pa[0].counter, 0);
        assert_eq!(pb[0].counter, 0);
        assert_eq!(pa[0].route_id, "a");
        assert_eq!(pb[0].route_id, "b");
        assert_eq!(
            &pa[0].bytes[..26],
            &[
                0xaa, 0x55, 0x01, 0x02, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00, 0x00, 0x00, 0x78, 0x05, 0x00, 0x00, 0x01, 0x00, 0x24, 0x00
            ]
        );
        assert_eq!(&pa[0].bytes[pa[0].bytes.len() - 2..], &[0xf2, 0xba]);
        assert_eq!(
            crc16_ccitt_false(&pa[0].bytes[..pa[0].bytes.len() - 2]),
            u16::from_le_bytes(pa[0].bytes[pa[0].bytes.len() - 2..].try_into().unwrap())
        );
        let clocked = a.packetize_with_clock(&converted, &FixedClock(1234));
        assert_eq!(
            u64::from_le_bytes(clocked[0].bytes[6..14].try_into().unwrap()),
            1234
        );
    }

    #[test]
    fn decode_then_convert_uses_one_parse_result() {
        let before = PARSE_CALLS.with(Cell::get);
        let envelope = decode_mapobj_frame(&fixture(), &FixedClock(7), 10_000).unwrap();
        let after_decode = PARSE_CALLS.with(Cell::get);
        assert_eq!(after_decode, before + 1);
        let converted = convert_mapobj(envelope, MapObjConversionConfig::default()).unwrap();
        assert_eq!(converted.mapobj.frame_id, 7);
        assert_eq!(PARSE_CALLS.with(Cell::get), after_decode);
    }

    fn with_header_crc(mut frame: Vec<u8>) -> Vec<u8> {
        let crc = crc32_iso_hdlc(&frame[..36]);
        frame[36..40].copy_from_slice(&crc.to_le_bytes());
        frame
    }

    fn rewrite_header_crc(frame: &mut [u8]) {
        let crc = crc32_iso_hdlc(&frame[..36]);
        frame[36..40].copy_from_slice(&crc.to_le_bytes());
    }

    #[test]
    fn semantic_invalid_frame_is_dropped_and_next_frame_is_decoded() {
        let mut invalid = fixture();
        invalid[64..72].copy_from_slice(&1u64.to_le_bytes());
        let mut decoder = MapObjTcpDecoder::new(Arc::new(FixedClock(3)));
        let events = decoder.push(&[invalid, fixture()].concat()).unwrap();
        assert!(matches!(events[0], TcpDecodeEvent::SemanticInvalid(_)));
        assert!(matches!(events[1], TcpDecodeEvent::Frame(_)));
    }

    #[test]
    fn bad_header_is_connection_fatal() {
        let mut invalid = fixture();
        invalid[0] ^= 0x01;
        let mut decoder = MapObjTcpDecoder::new(Arc::new(FixedClock(3)));
        let result = decoder.push_report(&[invalid, fixture()].concat());
        assert!(matches!(
            result.header_error,
            Some(HeaderDecodeError::BadMagic { .. })
        ));
        assert!(result.connection_closed);
        assert!(result.events.is_empty());
        assert_eq!(decoder.pending_len(), 0);
    }

    #[test]
    fn legacy_push_signature_returns_result_and_header_err() {
        let mut decoder = MapObjTcpDecoder::new(Arc::new(FixedClock(3)));
        let accepted: Result<Vec<TcpDecodeEvent>, HeaderDecodeError> = decoder.push(&fixture());
        assert!(
            matches!(accepted, Ok(events) if matches!(events.as_slice(), [TcpDecodeEvent::Frame(_)]))
        );
        let mut bad = fixture();
        bad[0] ^= 1;
        let rejected: Result<Vec<TcpDecodeEvent>, HeaderDecodeError> = decoder.push(&bad);
        assert!(matches!(rejected, Err(HeaderDecodeError::BadMagic { .. })));
    }

    fn legacy_event_exhaustive_match(event: &TcpDecodeEvent) -> bool {
        match event {
            TcpDecodeEvent::Frame(_) => true,
            TcpDecodeEvent::SemanticInvalid(_) => true,
        }
    }

    #[test]
    fn legacy_public_event_enum_remains_exhaustive_for_two_variants() {
        let mut decoder = MapObjTcpDecoder::new(Arc::new(FixedClock(3)));
        let events = decoder.push(&fixture()).unwrap();
        assert!(legacy_event_exhaustive_match(&events[0]));
    }

    #[test]
    fn segmented_valid_bad_header_then_following_frame_reports_prior_events_and_closes() {
        let mut bad = fixture();
        bad[0] ^= 1;
        let combined = [fixture(), bad, fixture()].concat();
        let mut decoder = MapObjTcpDecoder::new(Arc::new(FixedClock(3)));
        let mut events = Vec::new();
        let mut fatal = false;
        let mut header_error = false;
        for chunk in combined.chunks(17) {
            let result = decoder.push_events(chunk);
            events.extend(result.events);
            fatal |= result.connection_closed;
            header_error |= result.header_error.is_some();
        }
        assert!(fatal);
        assert!(header_error);
        assert!(matches!(events.first(), Some(TcpDecodeEvent::Frame(_))));
        assert_eq!(events.len(), 1);
        let after_close = decoder.push_report(&fixture());
        assert!(after_close.connection_closed);
        assert!(after_close.events.is_empty());
    }

    #[test]
    fn crc_mismatch_is_a_bad_header() {
        let mut frame = fixture();
        frame[36] ^= 0x80;
        assert!(matches!(
            decode_mapobj_header(&frame),
            Err(HeaderDecodeError::HeaderCrcMismatch { .. })
        ));
    }

    #[test]
    fn length_mismatch_is_a_bad_header() {
        let mut frame = fixture();
        frame[28..32].copy_from_slice(&125u32.to_le_bytes());
        rewrite_header_crc(&mut frame);
        assert!(matches!(
            decode_mapobj_header(&frame),
            Err(HeaderDecodeError::LengthMismatch {
                packet: 124,
                total: 125
            })
        ));
    }

    #[test]
    fn packet_no_mismatch_is_a_bad_header() {
        let mut frame = fixture();
        frame[32..34].copy_from_slice(&1u16.to_le_bytes());
        rewrite_header_crc(&mut frame);
        assert!(matches!(
            decode_mapobj_header(&frame),
            Err(HeaderDecodeError::InvalidPacketNumber {
                packet_no: 1,
                total_packet_count: 1
            })
        ));
    }

    #[test]
    fn total_packet_count_mismatch_is_a_bad_header() {
        let mut frame = fixture();
        frame[34..36].copy_from_slice(&2u16.to_le_bytes());
        rewrite_header_crc(&mut frame);
        assert!(matches!(
            decode_mapobj_header(&frame),
            Err(HeaderDecodeError::InvalidPacketNumber {
                packet_no: 0,
                total_packet_count: 2
            })
        ));
    }

    #[test]
    fn filtering_limit_and_zero_fill_are_explicit() {
        let mut frame = fixture();
        frame[80..84].copy_from_slice(&u32::MAX.to_le_bytes());
        let envelope =
            decode_mapobj_frame(&with_header_crc(frame), &FixedClock(7), 10_000).unwrap();
        let converted = convert_mapobj(envelope, MapObjConversionConfig::default()).unwrap();
        assert_eq!(converted.filtered_objects, 1);
        assert_eq!(converted.accepted_objects, 0);
        assert_eq!(
            &converted.payload[2..2 + FVUSS_OBJECT_BYTES],
            &[0u8; FVUSS_OBJECT_BYTES]
        );
        assert_eq!(converted.payload.len(), FVUSS_PAYLOAD_BYTES);
    }

    #[test]
    fn orientation_near_negative_zero_normalizes_to_35999() {
        let object = MapObjObject {
            id: 1,
            cfd: 1,
            height_type: 1,
            obj_type: 1,
            err_x: 0,
            err_y: 0,
            x1_cm: 0,
            y1_cm: 0,
            x2_cm: 1_000_000,
            y2_cm: -1,
            state: 0,
        };
        assert_eq!(orientation_hundredths(&object), 35_999);
    }

    #[test]
    fn rust_packetizer_matches_all_frozen_datagrams_byte_for_byte() {
        let envelope = decode_mapobj_frame(&fixture(), &FixedClock(7), 10_000).unwrap();
        let converted = convert_mapobj(envelope, MapObjConversionConfig::default()).unwrap();
        let mut packetizer = MapObjPacketizer::new("golden");
        let actual = packetizer.packetize(&converted);
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../../docs/mapobj-golden.json")).unwrap();
        let expected = golden["datagrams_hex"].as_array().unwrap();
        assert_eq!(expected.len(), 36);
        assert_eq!(actual.len(), expected.len());
        let mut output_hash = Sha256::new();
        for (packet, expected_hex) in actual.iter().zip(expected) {
            let expected_bytes = hex_bytes(expected_hex.as_str().unwrap());
            assert_eq!(packet.bytes, expected_bytes);
            output_hash.update(&packet.bytes);
        }
        let hash = format!("{:x}", output_hash.finalize());
        println!("M3_RUST_GOLDEN_SHA256={hash}");
        assert_eq!(
            hash,
            "2007018ba1a435b585e3f09b11f0af8e912dec35d7b7f7188c7bd1fe7b5966aa"
        );
    }

    fn hex_bytes(value: &str) -> Vec<u8> {
        (0..value.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&value[index..index + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn packetizer_fragment_boundaries_are_exact() {
        let envelope = decode_mapobj_frame(&fixture(), &FixedClock(7), 10_000).unwrap();
        let converted = convert_mapobj(envelope, MapObjConversionConfig::default()).unwrap();
        for length in [
            0usize,
            1,
            1_399,
            1_400,
            1_401,
            35 * 1_400,
            35 * 1_400 + 1,
            FVUSS_PAYLOAD_BYTES,
        ] {
            let mut frame = converted.clone();
            frame.payload = vec![0; length];
            let mut packetizer = MapObjPacketizer::new(format!("boundary-{length}"));
            let packets = packetizer.packetize(&frame);
            let expected = length.div_ceil(FVUSS_FRAGMENT_PAYLOAD_BYTES);
            assert_eq!(packets.len(), expected);
            if let Some(first) = packets.first() {
                assert_eq!(
                    first.bytes.len(),
                    FVUSS_FRAGMENT_HEADER_BYTES
                        + length.min(FVUSS_FRAGMENT_PAYLOAD_BYTES)
                        + FVUSS_FRAGMENT_CRC_BYTES
                );
                assert_eq!(first.sequence, 1);
            }
            if let Some(last) = packets.last() {
                let remainder = if length % FVUSS_FRAGMENT_PAYLOAD_BYTES == 0 {
                    FVUSS_FRAGMENT_PAYLOAD_BYTES
                } else {
                    length % FVUSS_FRAGMENT_PAYLOAD_BYTES
                };
                assert_eq!(
                    last.bytes.len(),
                    FVUSS_FRAGMENT_HEADER_BYTES + remainder + FVUSS_FRAGMENT_CRC_BYTES
                );
                assert_eq!(last.sequence as usize, expected);
            }
        }
    }

    #[test]
    fn real_tcp_udp_loopback_fragment_send_and_timing() {
        use std::io::{Read, Write};
        use std::net::{TcpListener, TcpStream, UdpSocket};
        use std::thread;
        use std::time::{Duration, Instant};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let listener_addr = listener.local_addr().unwrap();
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let receiver_addr = receiver.local_addr().unwrap();
        let frame = fixture();
        let writer = thread::spawn(move || {
            let mut stream = TcpStream::connect(listener_addr).unwrap();
            for chunk in frame.chunks(11) {
                stream.write_all(chunk).unwrap();
            }
        });
        let (mut stream, _) = listener.accept().unwrap();
        let started = Instant::now();
        let mut decoder = MapObjTcpDecoder::new(Arc::new(FixedClock(7)));
        let mut events = Vec::new();
        let mut buf = [0u8; 31];
        loop {
            let read = stream.read(&mut buf).unwrap();
            if read == 0 {
                break;
            }
            let report = decoder.push_report(&buf[..read]);
            assert!(!report.has_header_error());
            events.extend(report.events);
        }
        writer.join().unwrap();
        let envelope = events
            .into_iter()
            .find_map(|event| match event {
                TcpDecodeEvent::Frame(envelope) => Some(envelope),
                TcpDecodeEvent::SemanticInvalid(_) => None,
            })
            .unwrap();
        let converted = convert_mapobj(envelope, MapObjConversionConfig::default()).unwrap();
        let mut packetizer = MapObjPacketizer::new("loopback");
        let packets = packetizer.packetize(&converted);
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        for packet in &packets {
            sender.send_to(&packet.bytes, receiver_addr).unwrap();
        }
        let mut received = Vec::new();
        let mut buffer = vec![0u8; 1_500];
        while received.len() < packets.len() {
            let (size, _) = receiver.recv_from(&mut buffer).unwrap();
            received.push(buffer[..size].to_vec());
        }
        let elapsed_ns = started.elapsed().as_nanos();
        println!("M3_LOOPBACK_ELAPSED_NS={elapsed_ns}");
        assert_eq!(received.len(), FVUSS_FRAGMENT_COUNT);
        assert_eq!(received.first().unwrap().len(), 1_428);
        assert_eq!(received.last().unwrap().len(), 192);
        for (index, datagram) in received.iter().enumerate() {
            assert_eq!(
                u16::from_le_bytes(datagram[22..24].try_into().unwrap()),
                index as u16 + 1
            );
            assert_eq!(
                u16::from_le_bytes(datagram[24..26].try_into().unwrap()),
                FVUSS_FRAGMENT_COUNT as u16
            );
            assert_eq!(
                crc16_ccitt_false(&datagram[..datagram.len() - 2]),
                u16::from_le_bytes(datagram[datagram.len() - 2..].try_into().unwrap())
            );
        }
    }

    #[test]
    fn latest_only_keeps_newest_unstarted_frame_after_send_failure() {
        let make = |frame_id: u32| {
            let mut frame = fixture();
            frame[8..12].copy_from_slice(&frame_id.to_le_bytes());
            frame[72..76].copy_from_slice(&frame_id.to_le_bytes());
            let envelope =
                decode_mapobj_frame(&with_header_crc(frame), &FixedClock(7), 10_000).unwrap();
            convert_mapobj(envelope, MapObjConversionConfig::default()).unwrap()
        };
        let frame_a = make(7);
        let frame_b = make(8);
        let frame_c = make(9);
        let mut queue = LatestOnlyFrames::new();
        assert_eq!(queue.submit(frame_a), QueueOutcome::Accepted);
        let started = queue.begin_send().unwrap();
        assert_eq!(queue.submit(frame_b), QueueOutcome::Accepted);
        assert_eq!(queue.submit(frame_c), QueueOutcome::Replaced);
        assert_eq!(queue.pending_frame_id(), Some(9));
        let mut packetizer = MapObjPacketizer::new("route-a");
        let mut calls = 0usize;
        let failed = send_started_frame(&mut queue, &mut packetizer, started, |_packet| {
            calls += 1;
            Err("injected send failure".into())
        });
        assert!(failed.is_err());
        assert_eq!(calls, 1);
        assert_eq!(queue.pending_frame_id(), Some(9));
        let mut sent_packets = 0u16;
        let result = send_latest_only(&mut queue, &mut packetizer, |packet| {
            sent_packets += 1;
            assert_eq!(packet.bytes[22..24], sent_packets.to_le_bytes());
            Ok(())
        });
        assert_eq!(result.unwrap(), Some(36));
        assert!(!queue.pending());
        assert!(!queue.sending());
    }

    #[test]
    fn two_runtime_routes_keep_packet_counters_isolated() {
        let envelope = decode_mapobj_frame(&fixture(), &FixedClock(7), 10_000).unwrap();
        let frame = convert_mapobj(envelope, MapObjConversionConfig::default()).unwrap();
        let mut a = MapObjRuntimeRoute::new("route-a");
        let mut b = MapObjRuntimeRoute::new("route-b");
        a.submit(frame.clone());
        b.submit(frame);
        let mut a_first = None;
        let mut b_first = None;
        a.send_next(|packet| {
            if a_first.is_none() {
                a_first = Some(packet.counter);
            }
            Err("stop after first packet".into())
        })
        .unwrap_err();
        b.send_next(|packet| {
            if b_first.is_none() {
                b_first = Some(packet.counter);
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(a_first, Some(0));
        assert_eq!(b_first, Some(0));
    }

    #[test]
    fn failed_send_discards_unsent_counter_group() {
        let envelope = decode_mapobj_frame(&fixture(), &FixedClock(7), 10_000).unwrap();
        let frame = convert_mapobj(envelope, MapObjConversionConfig::default()).unwrap();
        let mut queue = LatestOnlyFrames::new();
        queue.submit(frame);
        let mut packetizer = MapObjPacketizer::new("route-a");
        let mut calls = 0usize;
        let result = send_latest_only(&mut queue, &mut packetizer, |_| {
            calls += 1;
            Err("injected send failure".into())
        });
        assert!(result.is_err());
        assert_eq!(calls, 1);
        assert_eq!(packetizer.next_counter(), 0);
    }
}
