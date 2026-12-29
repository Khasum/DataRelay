use bytes::BytesMut;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Write,
    net::SocketAddr,
    path::Path,
    sync::Arc,
    time::Instant,
};
use thiserror::Error;
use tokio::{
    io::AsyncReadExt,
    net::{TcpListener, TcpStream, UdpSocket},
    sync::{Mutex, Notify, Semaphore},
};

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("configuration rejected: {0}")]
    Config(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}
fn enabled_by_default() -> bool {
    true
}

fn default_connection_policy() -> String {
    "parallel".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub project_id: String,
    pub revision: u64,
    pub protocols: Vec<Protocol>,
    pub inputs: Vec<Input>,
    pub outputs: Vec<Output>,
    pub routes: Vec<Route>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protocol {
    pub id: String,
    pub bytes: usize,
    pub fields: Vec<Field>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: String,
    pub offset: usize,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub id: String,
    pub mode: String,
    pub bind: String,
    pub framing: Framing,
    pub protocol: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    #[serde(default)]
    pub fragmentation: Option<String>,
    #[serde(default = "default_connection_policy")]
    pub connection_policy: String,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Framing {
    pub fixed_bytes: usize,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub id: String,
    pub mode: String,
    pub target: String,
    pub protocol: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Route {
    pub id: String,
    pub from: String,
    pub to: String,
    pub map: HashMap<String, Mapping>,
    pub on_overflow: String,
    pub queue: Queue,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub field: String,
    #[serde(default = "one")]
    pub multiply: i64,
    #[serde(default)]
    pub add: i64,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Queue {
    pub mode: String,
    pub max_frames: usize,
    pub max_bytes: usize,
    pub when_full: String,
}
const fn one() -> i64 {
    1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntType {
    U8,
    I8,
    U16Le,
    U16Be,
    I16Le,
    I16Be,
    U32Le,
    U32Be,
    I32Le,
    I32Be,
}
impl IntType {
    pub fn parse(path: &str, value: &str) -> Result<Self, EngineError> {
        match value { "u8" => Ok(Self::U8), "i8" => Ok(Self::I8), "u16le" => Ok(Self::U16Le), "u16be" => Ok(Self::U16Be), "i16le" => Ok(Self::I16Le), "i16be" => Ok(Self::I16Be), "u32le" => Ok(Self::U32Le), "u32be" => Ok(Self::U32Be), "i32le" => Ok(Self::I32Le), "i32be" => Ok(Self::I32Be), other => Err(EngineError::Config(format!("{path}.type: unsupported type '{other}', M1 supports integer u8/i8/u16le/u16be/i16le/i16be/u32le/u32be/i32le/i32be"))) }
    }
    pub const fn width(self) -> usize {
        match self {
            Self::U8 | Self::I8 => 1,
            Self::U16Le | Self::U16Be | Self::I16Le | Self::I16Be => 2,
            _ => 4,
        }
    }
    pub fn range(self) -> (i128, i128) {
        match self {
            Self::U8 => (0, u8::MAX as i128),
            Self::I8 => (i8::MIN as i128, i8::MAX as i128),
            Self::U16Le | Self::U16Be => (0, u16::MAX as i128),
            Self::I16Le | Self::I16Be => (i16::MIN as i128, i16::MAX as i128),
            Self::U32Le | Self::U32Be => (0, u32::MAX as i128),
            Self::I32Le | Self::I32Be => (i32::MIN as i128, i32::MAX as i128),
        }
    }
}

pub fn load_config(path: impl AsRef<Path>) -> Result<Config, EngineError> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path)
        .map_err(|e| EngineError::Config(format!("config file '{}': {e}", path.display())))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let config: Config =
        serde_json::from_str(text).map_err(|e| EngineError::Config(format!("config JSON: {e}")))?;
    validate_config(&config)?;
    Ok(config)
}
fn check_socket(path: &str, value: &str, errors: &mut Vec<String>) {
    match value.parse::<SocketAddr>() {
        Ok(addr) if addr.port() == 0 => errors.push(format!("{path}: port 0 is not allowed")),
        Err(_) => errors.push(format!("{path}: invalid socket address '{value}'")),
        _ => {}
    }
}

pub fn validate_config(c: &Config) -> Result<(), EngineError> {
    let mut errors = Vec::new();
    if c.schema_version != 1 {
        errors.push(format!(
            "schema_version: unsupported {}, expected 1",
            c.schema_version
        ));
    }
    if c.project_id.trim().is_empty() {
        errors.push("project_id: must not be empty".into());
    }
    let mut ids = HashSet::new();
    for (i, p) in c.protocols.iter().enumerate() {
        let pp = format!("protocols[{i}]");
        if p.id.trim().is_empty() {
            errors.push(format!("{pp}.id: must not be empty"));
        }
        if !ids.insert(format!("protocol:{}", p.id)) {
            errors.push(format!("{pp}.id: duplicate '{}'", p.id));
        }
        if p.bytes == 0 {
            errors.push(format!("{pp}.bytes: must be > 0"));
        }
        let mut field_names = HashSet::new();
        let mut ranges = Vec::new();
        for (j, f) in p.fields.iter().enumerate() {
            let fp = format!("{pp}.fields[{j}]");
            let ty = match IntType::parse(&fp, &f.field_type) {
                Ok(t) => t,
                Err(e) => {
                    errors.push(e.to_string());
                    continue;
                }
            };
            if f.name.trim().is_empty() {
                errors.push(format!("{fp}.name: must not be empty"));
            }
            if !field_names.insert(f.name.clone()) {
                errors.push(format!("{fp}.name: duplicate '{}'", f.name));
            }
            let end = match f.offset.checked_add(ty.width()) {
                Some(x) => x,
                None => {
                    errors.push(format!("{fp}.offset: overflows"));
                    continue;
                }
            };
            if end > p.bytes {
                errors.push(format!(
                    "{fp}.offset: range {}..{} exceeds protocol bytes {}",
                    f.offset, end, p.bytes
                ));
            }
            for (a, b, n) in &ranges {
                if f.offset < *b && *a < end {
                    errors.push(format!("{fp}: overlaps field '{n}'"));
                }
            }
            ranges.push((f.offset, end, f.name.clone()));
        }
    }
    let mut endpoints = HashMap::<String, usize>::new();
    for (i, input) in c.inputs.iter().enumerate() {
        let p = format!("inputs[{i}]");
        if !ids.insert(format!("input:{}", input.id)) {
            errors.push(format!("{p}.id: duplicate '{}'", input.id));
        }
        if input.mode != "tcp_listen" && input.mode != "udp_listen" {
            errors.push(format!(
                "{p}.mode: unsupported '{}', M2 supports tcp_listen and udp_listen",
                input.mode
            ));
        }
        if input.mode == "tcp_listen"
            && input.connection_policy != "parallel"
            && input.connection_policy != "single-active"
        {
            errors.push(format!(
                "{p}.connection_policy: unsupported '{}', M2 supports parallel and single-active",
                input.connection_policy
            ));
        }
        if input.mode == "udp_listen" && input.connection_policy != "parallel" {
            errors.push(format!(
                "{p}.connection_policy: '{}' is only valid for tcp_listen",
                input.connection_policy
            ));
        }
        if input.framing.fixed_bytes == 0 {
            errors.push(format!("{p}.framing.fixed_bytes: must be > 0"));
        }
        check_socket(&format!("{p}.bind"), &input.bind, &mut errors);
        let endpoint_key = format!("{}:{}", input.mode, input.bind);
        if let Some(first) = endpoints.insert(endpoint_key.clone(), i) {
            errors.push(format!("{p}.bind: duplicate listener endpoint '{}' also declared by inputs[{first}], register one endpoint and subscribe routes", endpoint_key));
        }
        if let Some(fragmentation) = &input.fragmentation {
            if fragmentation != "none" && fragmentation != "disabled" {
                errors.push(format!("{p}.fragmentation: '{}' is unsupported in M2, UDP datagrams are single frames and application-layer fragmentation is rejected", fragmentation));
            }
        }
        if !c.protocols.iter().any(|x| x.id == input.protocol) {
            errors.push(format!(
                "{p}.protocol: unknown reference '{}'",
                input.protocol
            ));
        }
        if input.framing.fixed_bytes > 64 * 1024 * 1024 {
            errors.push(format!("{p}.framing.fixed_bytes: exceeds M1 limit"));
        }
        if input.mode == "udp_listen" && input.framing.fixed_bytes > 65_507 {
            errors.push(format!(
                "{p}.framing.fixed_bytes: {} exceeds UDP datagram payload limit 65507 bytes",
                input.framing.fixed_bytes
            ));
        }
        if let Some(proto) = c.protocols.iter().find(|x| x.id == input.protocol) {
            if input.framing.fixed_bytes != proto.bytes {
                errors.push(format!(
                    "{p}.framing.fixed_bytes: {} must equal protocol '{}' bytes {}",
                    input.framing.fixed_bytes, proto.id, proto.bytes
                ));
            }
        }
    }
    for (i, output) in c.outputs.iter().enumerate() {
        let p = format!("outputs[{i}]");
        if !ids.insert(format!("output:{}", output.id)) {
            errors.push(format!("{p}.id: duplicate '{}'", output.id));
        }
        if output.mode != "udp_send" {
            errors.push(format!(
                "{p}.mode: unsupported '{}', M2 supports udp_send",
                output.mode
            ));
        }
        check_socket(&format!("{p}.target"), &output.target, &mut errors);
        if !c.protocols.iter().any(|x| x.id == output.protocol) {
            errors.push(format!(
                "{p}.protocol: unknown reference '{}'",
                output.protocol
            ));
        }
    }
    for (i, route) in c.routes.iter().enumerate() {
        let p = format!("routes[{i}]");
        if !ids.insert(format!("route:{}", route.id)) {
            errors.push(format!("{p}.id: duplicate '{}'", route.id));
        }
        let input = c.inputs.iter().find(|x| x.id == route.from);
        let output = c.outputs.iter().find(|x| x.id == route.to);
        if input.is_none() {
            errors.push(format!("{p}.from: unknown input '{}'", route.from));
        }
        if output.is_none() {
            errors.push(format!("{p}.to: unknown output '{}'", route.to));
        }
        if route.on_overflow != "reject_frame" {
            errors.push(format!(
                "{p}.on_overflow: unsupported '{}', M2 supports reject_frame",
                route.on_overflow
            ));
        }
        if route.queue.mode != "fifo" && route.queue.mode != "latest-only" {
            errors.push(format!(
                "{p}.queue.mode: unsupported '{}', M2 supports fifo and latest-only",
                route.queue.mode
            ));
        }
        if route.queue.when_full != "drop_newest" {
            errors.push(format!(
                "{p}.queue.when_full: unsupported '{}', M2 supports drop_newest; backpressure is not implemented",
                route.queue.when_full
            ));
        }
        if route.queue.max_frames == 0 {
            errors.push(format!("{p}.queue.max_frames: must be > 0"));
        }
        if route.queue.max_bytes == 0 {
            errors.push(format!("{p}.queue.max_bytes: must be > 0"));
        }
        if let (Some(input), Some(output)) = (input, output) {
            if let (Some(ip), Some(op)) = (
                c.protocols.iter().find(|x| x.id == input.protocol),
                c.protocols.iter().find(|x| x.id == output.protocol),
            ) {
                let in_names: HashSet<_> = ip.fields.iter().map(|x| x.name.as_str()).collect();
                let out_fields: HashMap<_, _> =
                    op.fields.iter().map(|x| (x.name.as_str(), x)).collect();
                for (name, mapping) in &route.map {
                    if !out_fields.contains_key(name.as_str()) {
                        errors.push(format!("{p}.map.{name}: output field does not exist"));
                    }
                    if !in_names.contains(mapping.field.as_str()) {
                        errors.push(format!(
                            "{p}.map.{name}.field: input field '{}' does not exist",
                            mapping.field
                        ));
                    }
                }
                for f in &op.fields {
                    if !route.map.contains_key(&f.name) {
                        errors.push(format!("{p}.map: missing output field '{}'", f.name));
                    }
                }
            }
        }
    }
    if c.inputs.is_empty() {
        errors.push("inputs: at least one input is required".into());
    }
    if c.outputs.is_empty() {
        errors.push("outputs: at least one output is required".into());
    }
    if c.routes.is_empty() {
        errors.push("routes: at least one route is required".into());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(EngineError::Config(errors.join("; ")))
    }
}

fn read_integer(bytes: &[u8], ty: IntType) -> i128 {
    match ty {
        IntType::U8 => bytes[0] as i128,
        IntType::I8 => (bytes[0] as i8) as i128,
        IntType::U16Le => u16::from_le_bytes([bytes[0], bytes[1]]) as i128,
        IntType::U16Be => u16::from_be_bytes([bytes[0], bytes[1]]) as i128,
        IntType::I16Le => i16::from_le_bytes([bytes[0], bytes[1]]) as i128,
        IntType::I16Be => i16::from_be_bytes([bytes[0], bytes[1]]) as i128,
        IntType::U32Le => u32::from_le_bytes(bytes.try_into().unwrap()) as i128,
        IntType::U32Be => u32::from_be_bytes(bytes.try_into().unwrap()) as i128,
        IntType::I32Le => i32::from_le_bytes(bytes.try_into().unwrap()) as i128,
        IntType::I32Be => i32::from_be_bytes(bytes.try_into().unwrap()) as i128,
    }
}
fn write_integer(out: &mut [u8], ty: IntType, value: i128) {
    match ty {
        IntType::U8 => out[0] = value as u8,
        IntType::I8 => out[0] = value as i8 as u8,
        IntType::U16Le => out.copy_from_slice(&(value as u16).to_le_bytes()),
        IntType::U16Be => out.copy_from_slice(&(value as u16).to_be_bytes()),
        IntType::I16Le => out.copy_from_slice(&(value as i16).to_le_bytes()),
        IntType::I16Be => out.copy_from_slice(&(value as i16).to_be_bytes()),
        IntType::U32Le => out.copy_from_slice(&(value as u32).to_le_bytes()),
        IntType::U32Be => out.copy_from_slice(&(value as u32).to_be_bytes()),
        IntType::I32Le => out.copy_from_slice(&(value as i32).to_le_bytes()),
        IntType::I32Be => out.copy_from_slice(&(value as i32).to_be_bytes()),
    }
}

pub fn transform(
    route: &Route,
    input: &Input,
    output: &Output,
    protocols: &[Protocol],
    frame: &[u8],
) -> Result<Vec<u8>, String> {
    let ip = protocols
        .iter()
        .find(|p| p.id == input.protocol)
        .ok_or_else(|| "input protocol missing".to_string())?;
    let op = protocols
        .iter()
        .find(|p| p.id == output.protocol)
        .ok_or_else(|| "output protocol missing".to_string())?;
    if frame.len() != ip.bytes {
        return Err(format!("frame length {} != {}", frame.len(), ip.bytes));
    }
    let mut result = vec![0u8; op.bytes];
    for of in &op.fields {
        let mapping = route
            .map
            .get(&of.name)
            .ok_or_else(|| format!("missing mapping '{}'", of.name))?;
        let inf = ip
            .fields
            .iter()
            .find(|f| f.name == mapping.field)
            .ok_or_else(|| format!("input field '{}' missing", mapping.field))?;
        let ity = IntType::parse("input field", &inf.field_type).map_err(|e| e.to_string())?;
        let oty = IntType::parse("output field", &of.field_type).map_err(|e| e.to_string())?;
        let raw = read_integer(&frame[inf.offset..inf.offset + ity.width()], ity);
        let scaled = raw
            .checked_mul(mapping.multiply as i128)
            .and_then(|x| x.checked_add(mapping.add as i128))
            .ok_or_else(|| format!("overflow mapping '{}' arithmetic", of.name))?;
        let (min, max) = oty.range();
        if scaled < min || scaled > max {
            return Err(format!(
                "overflow output field '{}' value {} outside {}..{}",
                of.name, scaled, min, max
            ));
        }
        write_integer(&mut result[of.offset..of.offset + oty.width()], oty, scaled);
    }
    Ok(result)
}
pub fn frame_from_chunks(chunks: &[&[u8]], frame_size: usize) -> Vec<Vec<u8>> {
    let mut buf = BytesMut::new();
    let mut output = Vec::new();
    for chunk in chunks {
        buf.extend_from_slice(chunk);
        while buf.len() >= frame_size {
            output.push(buf.split_to(frame_size).freeze().to_vec());
        }
    }
    output
}

#[derive(Debug, Default)]
struct RouteStatsData {
    state: String,
    received: u64,
    accepted: u64,
    rejected: u64,
    sent: u64,
    frame_sent: u64,
    packet_sent: u64,
    dropped: u64,
    queue_full: u64,
    frame_replaced: u64,
    parse_errors: u64,
    send_failures: u64,
    last_error: Option<String>,
}
#[derive(Debug, Serialize)]
struct RouteStatus {
    route_id: String,
    state: String,
    input_id: String,
    bind: String,
    output_id: String,
    target: String,
    received: u64,
    accepted: u64,
    rejected: u64,
    sent: u64,
    frame_sent: u64,
    packet_sent: u64,
    dropped: u64,
    queue_full: u64,
    frame_replaced: u64,
    parse_errors: u64,
    send_failures: u64,
    queue_depth: usize,
    last_error: Option<String>,
}
struct FrameQueue {
    config: Queue,
    inner: Mutex<QueueInner>,
    notify: Notify,
}

#[derive(Debug, Serialize)]
pub struct QueueBenchmark {
    pub samples: usize,
    pub p50_us: f64,
    pub p99_us: f64,
    pub throughput_ops_per_sec: f64,
}
#[derive(Default)]
struct QueueInner {
    frames: VecDeque<Vec<u8>>,
    bytes: usize,
}
enum PushOutcome {
    Accepted,
    Replaced,
    Full,
}
impl FrameQueue {
    fn new(config: Queue) -> Self {
        Self {
            config,
            inner: Mutex::new(QueueInner::default()),
            notify: Notify::new(),
        }
    }
    async fn push(&self, frame: Vec<u8>) -> PushOutcome {
        if frame.len() > self.config.max_bytes {
            return PushOutcome::Full;
        }
        let mut inner = self.inner.lock().await;
        if self.config.mode == "latest-only" {
            if inner.frames.is_empty() {
                inner.bytes = frame.len();
                inner.frames.push_back(frame);
                drop(inner);
                self.notify.notify_one();
                return PushOutcome::Accepted;
            }
            // latest-only is deliberately a one-frame queue even when a
            // larger max_frames value is supplied. Remove every stale frame
            // before inserting the bounded replacement.
            inner.frames.clear();
            inner.bytes = frame.len();
            inner.frames.push_back(frame);
            drop(inner);
            self.notify.notify_one();
            return PushOutcome::Replaced;
        }
        let full = inner.frames.len() >= self.config.max_frames
            || inner.bytes.saturating_add(frame.len()) > self.config.max_bytes;
        if full {
            return PushOutcome::Full;
        }
        inner.bytes += frame.len();
        inner.frames.push_back(frame);
        drop(inner);
        self.notify.notify_one();
        PushOutcome::Accepted
    }
    async fn pop(&self) -> Vec<u8> {
        loop {
            let mut inner = self.inner.lock().await;
            if let Some(frame) = inner.frames.pop_front() {
                inner.bytes = inner.bytes.saturating_sub(frame.len());
                return frame;
            }
            drop(inner);
            self.notify.notified().await;
        }
    }
    async fn depth(&self) -> usize {
        self.inner.lock().await.frames.len()
    }
}

pub async fn benchmark_frame_queue(samples: usize) -> QueueBenchmark {
    let samples = samples.max(1);
    let queue = FrameQueue::new(Queue {
        mode: "fifo".into(),
        max_frames: 1,
        max_bytes: 64,
        when_full: "drop_newest".into(),
    });
    let mut durations = Vec::with_capacity(samples);
    let started = Instant::now();
    for index in 0..samples {
        let operation_started = Instant::now();
        let frame = vec![(index & 0xff) as u8, 0x01, 0x09];
        let outcome = queue.push(frame).await;
        debug_assert!(matches!(outcome, PushOutcome::Accepted));
        let _ = queue.pop().await;
        durations.push(operation_started.elapsed().as_nanos());
    }
    durations.sort_unstable();
    let percentile = |quantile: f64| {
        let index = ((durations.len() - 1) as f64 * quantile).round() as usize;
        durations[index] as f64 / 1_000.0
    };
    QueueBenchmark {
        samples,
        p50_us: percentile(0.50),
        p99_us: percentile(0.99),
        throughput_ops_per_sec: samples as f64 / started.elapsed().as_secs_f64(),
    }
}
struct RuntimeRoute {
    route: Route,
    input: Input,
    output: Output,
    queue: Arc<FrameQueue>,
    stats: Arc<Mutex<RouteStatsData>>,
    paused: bool,
}
impl RuntimeRoute {
    async fn set_status(&self, change: impl FnOnce(&mut RouteStatsData)) {
        {
            let mut stats = self.stats.lock().await;
            change(&mut stats);
        }
        self.emit_status().await;
    }
    async fn emit_status(&self) {
        let depth = self.queue.depth().await;
        let stats = self.stats.lock().await;
        let status = RouteStatus {
            route_id: self.route.id.clone(),
            state: stats.state.clone(),
            input_id: self.input.id.clone(),
            bind: self.input.bind.clone(),
            output_id: self.output.id.clone(),
            target: self.output.target.clone(),
            received: stats.received,
            accepted: stats.accepted,
            rejected: stats.rejected,
            sent: stats.sent,
            frame_sent: stats.frame_sent,
            packet_sent: stats.packet_sent,
            dropped: stats.dropped,
            queue_full: stats.queue_full,
            frame_replaced: stats.frame_replaced,
            parse_errors: stats.parse_errors,
            send_failures: stats.send_failures,
            queue_depth: depth,
            last_error: stats.last_error.clone(),
        };
        println!(
            "STATUS {}",
            serde_json::to_string(&status).unwrap_or_else(|_| "{}".into())
        );
        let _ = std::io::stdout().flush();
    }
}
fn loopback_scope(value: &str) -> &'static str {
    match value.parse::<SocketAddr>() {
        Ok(addr) if addr.ip().is_loopback() => "engine-host-loopback",
        Ok(_) => "network-interface",
        Err(_) => "invalid",
    }
}

fn flush_stdout() {
    let _ = std::io::stdout().flush();
}

async fn dispatch_frame(routes: &[Arc<RuntimeRoute>], protocols: &[Protocol], frame: &[u8]) {
    for runtime in routes {
        runtime
            .set_status(|s| s.received = s.received.saturating_add(1))
            .await;
        if runtime.paused {
            runtime
                .set_status(|s| {
                    s.dropped = s.dropped.saturating_add(1);
                    s.last_error = Some("route paused".into())
                })
                .await;
            continue;
        }
        let encoded = match transform(
            &runtime.route,
            &runtime.input,
            &runtime.output,
            protocols,
            frame,
        ) {
            Ok(x) => x,
            Err(reason) => {
                runtime
                    .set_status(|s| {
                        s.rejected = s.rejected.saturating_add(1);
                        s.parse_errors = s.parse_errors.saturating_add(1);
                        s.dropped = s.dropped.saturating_add(1);
                        s.last_error = Some(reason)
                    })
                    .await;
                continue;
            }
        };
        match runtime.queue.push(encoded).await {
            PushOutcome::Accepted => {
                runtime
                    .set_status(|s| s.accepted = s.accepted.saturating_add(1))
                    .await;
                println!(
                    "FRAME_ACCEPTED route={} input={} output={}",
                    runtime.route.id, runtime.input.id, runtime.output.id
                )
            }
            PushOutcome::Replaced => {
                runtime
                    .set_status(|s| {
                        s.accepted = s.accepted.saturating_add(1);
                        s.frame_replaced = s.frame_replaced.saturating_add(1);
                        s.dropped = s.dropped.saturating_add(1)
                    })
                    .await
            }
            PushOutcome::Full => {
                runtime
                    .set_status(|s| {
                        s.queue_full = s.queue_full.saturating_add(1);
                        s.dropped = s.dropped.saturating_add(1);
                        s.last_error = Some("bounded queue full".into())
                    })
                    .await
            }
        }
    }
}

async fn route_sender(runtime: Arc<RuntimeRoute>) {
    if runtime.paused {
        runtime.emit_status().await;
        return;
    }
    let socket = match UdpSocket::bind("0.0.0.0:0").await {
        Ok(s) => s,
        Err(e) => {
            runtime
                .set_status(|s| {
                    s.state = "error".into();
                    s.send_failures += 1;
                    s.last_error = Some(format!("output bind failed: {e}"))
                })
                .await;
            return;
        }
    };
    let target: SocketAddr = match runtime.output.target.parse() {
        Ok(t) => t,
        Err(e) => {
            runtime
                .set_status(|s| {
                    s.state = "error".into();
                    s.send_failures += 1;
                    s.last_error = Some(format!("output target parse failed: {e}"))
                })
                .await;
            return;
        }
    };
    runtime.emit_status().await;
    loop {
        let frame = runtime.queue.pop().await;
        match socket.send_to(&frame, target).await {
            Ok(_) => {
                runtime
                    .set_status(|s| {
                        s.sent += 1;
                        s.frame_sent += 1;
                        s.packet_sent += 1;
                    })
                    .await
            }
            Err(e) => {
                runtime
                    .set_status(|s| {
                        s.send_failures += 1;
                        s.dropped += 1;
                        s.last_error = Some(format!("send failed: {e}"))
                    })
                    .await
            }
        }
    }
}

async fn handle_tcp_connection(
    mut stream: TcpStream,
    peer: SocketAddr,
    input: Input,
    routes: Vec<Arc<RuntimeRoute>>,
    protocols: Arc<Vec<Protocol>>,
) {
    let mut pending = BytesMut::with_capacity(input.framing.fixed_bytes);
    let mut chunk = vec![0u8; input.framing.fixed_bytes.clamp(4096, 64 * 1024)];
    loop {
        match stream.read(&mut chunk).await {
            Ok(0) => break,
            Ok(size) => {
                pending.extend_from_slice(&chunk[..size]);
                while pending.len() >= input.framing.fixed_bytes {
                    let frame = pending.split_to(input.framing.fixed_bytes).to_vec();
                    dispatch_frame(&routes, &protocols, &frame).await;
                }
            }
            Err(e) => {
                println!("DISCONNECTED peer={peer} residual_bytes_dropped=true error={e}");
                return;
            }
        }
    }
    println!(
        "DISCONNECTED peer={peer} residual_bytes_dropped={} residual_bytes={}",
        !pending.is_empty(),
        pending.len()
    );
}
async fn tcp_input_loop(
    listener: TcpListener,
    input: Input,
    routes: Vec<Arc<RuntimeRoute>>,
    protocols: Arc<Vec<Protocol>>,
) -> Result<(), EngineError> {
    let active_connection =
        (input.connection_policy == "single-active").then(|| Arc::new(Semaphore::new(1)));
    loop {
        let (stream, peer) = listener.accept().await?;
        let permit = if let Some(limiter) = &active_connection {
            match limiter.clone().try_acquire_owned() {
                Ok(permit) => Some(permit),
                Err(_) => {
                    println!(
                        "CONNECTION_REJECTED input={} peer={} reason=single-active",
                        input.id, peer
                    );
                    continue;
                }
            }
        } else {
            None
        };
        println!("CONNECTED input={} peer={peer}", input.id);
        let r = routes.clone();
        let i = input.clone();
        let p = protocols.clone();
        tokio::spawn(async move {
            handle_tcp_connection(stream, peer, i, r, p).await;
            drop(permit);
        });
    }
}
async fn udp_input_loop(
    socket: UdpSocket,
    input: Input,
    routes: Vec<Arc<RuntimeRoute>>,
    protocols: Arc<Vec<Protocol>>,
) -> Result<(), EngineError> {
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let (size, peer) = socket.recv_from(&mut buffer).await?;
        println!("DATAGRAM input={} peer={peer} bytes={size}", input.id);
        dispatch_frame(&routes, &protocols, &buffer[..size]).await;
    }
}
enum BoundInput {
    Tcp(Input, TcpListener),
    Udp(Input, UdpSocket),
}
pub async fn run(config: Config) -> Result<(), EngineError> {
    run_with_paused(config, &HashSet::new()).await
}
pub async fn run_with_paused(
    config: Config,
    paused_routes: &HashSet<String>,
) -> Result<(), EngineError> {
    validate_config(&config)?;
    let protocols = Arc::new(config.protocols.clone());
    let mut runtimes = Vec::new();
    let mut subscriptions: HashMap<String, Vec<Arc<RuntimeRoute>>> = HashMap::new();
    for route in &config.routes {
        let input = config
            .inputs
            .iter()
            .find(|x| x.id == route.from)
            .expect("validated input reference")
            .clone();
        let output = config
            .outputs
            .iter()
            .find(|x| x.id == route.to)
            .expect("validated output reference")
            .clone();
        let paused = !route.enabled
            || !input.enabled
            || !output.enabled
            || paused_routes.contains(&route.id);
        let runtime = Arc::new(RuntimeRoute {
            route: route.clone(),
            input,
            output,
            queue: Arc::new(FrameQueue::new(route.queue.clone())),
            stats: Arc::new(Mutex::new(RouteStatsData {
                state: if paused {
                    "paused".into()
                } else {
                    "running".into()
                },
                ..Default::default()
            })),
            paused,
        });
        subscriptions
            .entry(runtime.input.id.clone())
            .or_default()
            .push(runtime.clone());
        runtimes.push(runtime);
    }
    let mut bound_inputs = Vec::new();
    for input in &config.inputs {
        if !input.enabled {
            println!(
                "INPUT_DISABLED input_id={} mode={} bind={} scope={}",
                input.id,
                input.mode,
                input.bind,
                loopback_scope(&input.bind)
            );
            continue;
        }
        match input.mode.as_str() {
            "tcp_listen" => bound_inputs.push(BoundInput::Tcp(
                input.clone(),
                TcpListener::bind(&input.bind).await?,
            )),
            "udp_listen" => bound_inputs.push(BoundInput::Udp(
                input.clone(),
                UdpSocket::bind(&input.bind).await?,
            )),
            _ => unreachable!(),
        }
    }
    for runtime in &runtimes {
        println!("ROUTE_REGISTERED route_id={} input_id={} bind={} output_id={} target={} input_scope={} target_scope={} queue_mode={} max_frames={} max_bytes={} state={}",runtime.route.id,runtime.input.id,runtime.input.bind,runtime.output.id,runtime.output.target,loopback_scope(&runtime.input.bind),loopback_scope(&runtime.output.target),runtime.route.queue.mode,runtime.route.queue.max_frames,runtime.route.queue.max_bytes,if runtime.paused{"paused"}else{"running"});
        let r = runtime.clone();
        tokio::spawn(async move { route_sender(r).await });
    }
    for bound in bound_inputs {
        match bound {
            BoundInput::Tcp(input, listener) => {
                let routes = subscriptions.remove(&input.id).unwrap_or_default();
                println!(
                    "LISTENING input_id={} mode=tcp_listen bind={} scope={} subscribers={}",
                    input.id,
                    input.bind,
                    loopback_scope(&input.bind),
                    routes.len()
                );
                flush_stdout();
                let p = protocols.clone();
                tokio::spawn(async move {
                    if let Err(e) = tcp_input_loop(listener, input, routes, p).await {
                        eprintln!("input tcp loop stopped: {e}");
                    }
                });
            }
            BoundInput::Udp(input, socket) => {
                let routes = subscriptions.remove(&input.id).unwrap_or_default();
                println!(
                    "LISTENING input_id={} mode=udp_listen bind={} scope={} subscribers={}",
                    input.id,
                    input.bind,
                    loopback_scope(&input.bind),
                    routes.len()
                );
                flush_stdout();
                let p = protocols.clone();
                tokio::spawn(async move {
                    if let Err(e) = udp_input_loop(socket, input, routes, p).await {
                        eprintln!("input udp loop stopped: {e}");
                    }
                });
            }
        }
    }
    if let (Some(input), Some(output)) = (
        config.inputs.iter().find(|x| x.mode == "tcp_listen"),
        config.outputs.first(),
    ) {
        println!(
            "LISTENING tcp={} udp_target={} project={} revision={}",
            input.bind, output.target, config.project_id, config.revision
        );
    }
    println!("READY");
    flush_stdout();
    let _ = tokio::signal::ctrl_c().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Deserialize)]
    struct ParityFixture {
        cases: Vec<ParityCase>,
    }

    #[derive(Debug, Deserialize)]
    struct ParityCase {
        name: String,
        valid: bool,
        config: serde_json::Value,
    }

    #[test]
    fn shared_typescript_runtime_validation_fixtures_stay_in_parity() {
        let fixtures: ParityFixture =
            serde_json::from_str(include_str!("../../config/validation-parity.json"))
                .expect("shared parity fixture must be valid JSON");
        for fixture in fixtures.cases {
            let accepted = match serde_json::from_value::<Config>(fixture.config) {
                Ok(config) => validate_config(&config).is_ok(),
                Err(_) => false,
            };
            assert_eq!(accepted, fixture.valid, "parity fixture {}", fixture.name);
        }
    }

    #[test]
    fn socket_address_constraints_reject_hostnames_and_invalid_ports() {
        let mut c = config();
        c.inputs[0].bind = "localhost:15001".into();
        let error = validate_config(&c).unwrap_err().to_string();
        assert!(error.contains("invalid socket address"), "{error}");

        c.inputs[0].bind = "relay.example.com:15001".into();
        let error = validate_config(&c).unwrap_err().to_string();
        assert!(error.contains("invalid socket address"), "{error}");

        c.inputs[0].bind = "127.0.0.1:0".into();
        let error = validate_config(&c).unwrap_err().to_string();
        assert!(error.contains("port 0 is not allowed"), "{error}");

        c.inputs[0].bind = "127.0.0.1:15001".into();
        c.outputs[0].target = "127.0.0.1:65536".into();
        let error = validate_config(&c).unwrap_err().to_string();
        assert!(error.contains("invalid socket address"), "{error}");
    }

    fn config() -> Config {
        serde_json::from_str(include_str!("../../config/thermal-demo.json")).unwrap()
    }
    #[test]
    fn golden_positive_and_negative() {
        let c = config();
        let i = &c.inputs[0];
        let o = &c.outputs[0];
        let r = &c.routes[0];
        assert_eq!(
            transform(r, i, o, &c.protocols, &[7, 1, 9]).unwrap(),
            vec![7, 0, 0x5a, 0x0a]
        );
        assert_eq!(
            transform(r, i, o, &c.protocols, &[7, 0xff, 0xdd]).unwrap(),
            vec![7, 0, 0xa2, 0xfe]
        );
    }
    #[test]
    fn chunks_wait_and_contiguous() {
        assert_eq!(
            frame_from_chunks(&[&[7], &[1, 9, 7], &[0xff, 0xdd]], 3),
            vec![vec![7, 1, 9], vec![7, 0xff, 0xdd]]
        );
    }
    #[test]
    fn overflow_rejected() {
        let c = config();
        assert!(transform(
            &c.routes[0],
            &c.inputs[0],
            &c.outputs[0],
            &c.protocols,
            &[7, 0x0f, 0xa0]
        )
        .is_err());
    }
    #[test]
    fn invalid_config_path_error() {
        let mut c = config();
        c.routes[0].map.remove("centi_c");
        let e = validate_config(&c).unwrap_err().to_string();
        assert!(e.contains("routes[0].map") && e.contains("centi_c"));
    }
    #[test]
    fn duplicate_listener_endpoint_is_rejected() {
        let mut c = config();
        let mut second = c.inputs[0].clone();
        second.id = "in2".into();
        c.inputs.push(second);
        let e = validate_config(&c).unwrap_err().to_string();
        assert!(e.contains("duplicate listener endpoint"));
    }
    #[test]
    fn udp_fragmentation_is_explicitly_rejected() {
        let mut c = config();
        c.inputs[0].mode = "udp_listen".into();
        c.inputs[0].fragmentation = Some("application-v1".into());
        let e = validate_config(&c).unwrap_err().to_string();
        assert!(e.contains("application-layer fragmentation"));
    }

    #[test]
    fn udp_fixed_bytes_respects_datagram_limit() {
        let mut c = config();
        c.inputs[0].mode = "udp_listen".into();
        c.inputs[0].framing.fixed_bytes = 65_508;
        let e = validate_config(&c).unwrap_err().to_string();
        assert!(e.contains("UDP datagram payload limit 65507"));
    }

    #[test]
    fn single_active_tcp_policy_is_valid_and_udp_rejects_it() {
        let mut c = config();
        c.inputs[0].connection_policy = "single-active".into();
        validate_config(&c).unwrap();
        c.inputs[0].mode = "udp_listen".into();
        let e = validate_config(&c).unwrap_err().to_string();
        assert!(e.contains("only valid for tcp_listen"));
    }
    #[tokio::test]
    async fn latest_only_is_one_frame_with_variable_lengths_and_strict_bytes() {
        let q = FrameQueue::new(Queue {
            mode: "latest-only".into(),
            max_frames: 4,
            max_bytes: 4,
            when_full: "drop_newest".into(),
        });
        assert!(matches!(q.push(vec![1]).await, PushOutcome::Accepted));
        assert!(matches!(q.push(vec![2, 3, 4]).await, PushOutcome::Replaced));
        assert_eq!(q.depth().await, 1);
        assert!(matches!(
            q.push(vec![5, 6, 7, 8]).await,
            PushOutcome::Replaced
        ));
        assert_eq!(q.depth().await, 1);
        assert_eq!(q.pop().await, vec![5, 6, 7, 8]);
        assert!(matches!(
            q.push(vec![9, 10, 11, 12, 13]).await,
            PushOutcome::Full
        ));
        assert_eq!(q.depth().await, 0);
    }

    #[tokio::test]
    async fn latest_only_replaces_at_max_bytes_boundary() {
        let q = FrameQueue::new(Queue {
            mode: "latest-only".into(),
            max_frames: 8,
            max_bytes: 3,
            when_full: "drop_newest".into(),
        });
        assert!(matches!(q.push(vec![1, 2, 3]).await, PushOutcome::Accepted));
        assert!(matches!(q.push(vec![4, 5, 6]).await, PushOutcome::Replaced));
        assert_eq!(q.depth().await, 1);
        assert_eq!(q.pop().await, vec![4, 5, 6]);
    }

    #[test]
    fn backpressure_is_rejected_instead_of_dropping() {
        let mut c = config();
        c.routes[0].queue.when_full = "backpressure".into();
        let error = validate_config(&c).unwrap_err().to_string();
        assert!(error.contains("backpressure is not implemented"));
    }

    #[tokio::test]
    async fn fifo_remains_bounded_by_frames_and_bytes() {
        let q = FrameQueue::new(Queue {
            mode: "fifo".into(),
            max_frames: 1,
            max_bytes: 4,
            when_full: "drop_newest".into(),
        });
        assert!(matches!(q.push(vec![1]).await, PushOutcome::Accepted));
        assert!(matches!(q.push(vec![2]).await, PushOutcome::Full));
    }
}

#[doc = "M3 MapObj adapter"]
pub mod mapobj;
