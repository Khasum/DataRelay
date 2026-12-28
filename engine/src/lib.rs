use bytes::BytesMut;
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    path::Path,
};
use thiserror::Error;
use tokio::{
    io::AsyncReadExt,
    net::{TcpListener, UdpSocket},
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
        match value {
            "u8" => Ok(Self::U8), "i8" => Ok(Self::I8),
            "u16le" => Ok(Self::U16Le), "u16be" => Ok(Self::U16Be),
            "i16le" => Ok(Self::I16Le), "i16be" => Ok(Self::I16Be),
            "u32le" => Ok(Self::U32Le), "u32be" => Ok(Self::U32Be),
            "i32le" => Ok(Self::I32Le), "i32be" => Ok(Self::I32Be),
            other => Err(EngineError::Config(format!(
                "{path}.type: unsupported type '{other}', M1 supports integer u8/i8/u16le/u16be/i16le/i16be/u32le/u32be/i32le/i32be"
            ))),
        }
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
        let mut ranges: Vec<(usize, usize, String)> = Vec::new();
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
    for (i, input) in c.inputs.iter().enumerate() {
        let p = format!("inputs[{i}]");
        if !ids.insert(format!("input:{}", input.id)) {
            errors.push(format!("{p}.id: duplicate '{}'", input.id));
        }
        if input.mode != "tcp_listen" {
            errors.push(format!(
                "{p}.mode: unsupported '{}', M1 supports tcp_listen",
                input.mode
            ));
        }
        if input.framing.fixed_bytes == 0 {
            errors.push(format!("{p}.framing.fixed_bytes: must be > 0"));
        }
        match input.bind.parse::<SocketAddr>() {
            Ok(addr) if addr.port() == 0 => errors.push(format!("{p}.bind: port 0 is not allowed")),
            Err(_) => errors.push(format!("{p}.bind: invalid socket address '{}'", input.bind)),
            _ => {}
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
                "{p}.mode: unsupported '{}', M1 supports udp_send",
                output.mode
            ));
        }
        match output.target.parse::<SocketAddr>() {
            Ok(addr) if addr.port() == 0 => {
                errors.push(format!("{p}.target: port 0 is not allowed"))
            }
            Err(_) => errors.push(format!(
                "{p}.target: invalid socket address '{}'",
                output.target
            )),
            _ => {}
        }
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
                "{p}.on_overflow: unsupported '{}', M1 supports reject_frame",
                route.on_overflow
            ));
        }
        if route.queue.mode != "fifo" {
            errors.push(format!(
                "{p}.queue.mode: unsupported '{}', M1 supports fifo",
                route.queue.mode
            ));
        }
        if route.queue.when_full != "backpressure" {
            errors.push(format!(
                "{p}.queue.when_full: unsupported '{}', M1 supports backpressure",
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
            let in_proto = c.protocols.iter().find(|x| x.id == input.protocol);
            let out_proto = c.protocols.iter().find(|x| x.id == output.protocol);
            if let (Some(ip), Some(op)) = (in_proto, out_proto) {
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
    if c.inputs.len() != 1 {
        errors.push(format!(
            "inputs: M1 requires exactly one tcp_listen input, got {}",
            c.inputs.len()
        ));
    }
    if c.outputs.len() != 1 {
        errors.push(format!(
            "outputs: M1 requires exactly one udp_send output, got {}",
            c.outputs.len()
        ));
    }
    if c.routes.len() != 1 {
        errors.push(format!(
            "routes: M1 requires exactly one route, got {}",
            c.routes.len()
        ));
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
            let frame = buf.split_to(frame_size).freeze();
            output.push(frame.to_vec());
        }
    }
    output
}

pub async fn run(config: Config) -> Result<(), EngineError> {
    let input = config.inputs[0].clone();
    let output = config.outputs[0].clone();
    let route = config.routes[0].clone();
    let listener = TcpListener::bind(&input.bind).await?;
    let udp = UdpSocket::bind("0.0.0.0:0").await?;
    let target: SocketAddr = output.target.parse().expect("validated target");
    println!(
        "LISTENING tcp={} udp_target={} project={} revision={}",
        input.bind, output.target, config.project_id, config.revision
    );
    println!("READY");
    let mut connections = 0u64;
    let mut frames = 0u64;
    let mut rejected = 0u64;
    loop {
        let (mut stream, peer) = listener.accept().await?;
        connections += 1;
        println!("CONNECTED peer={} connections={}", peer, connections);
        let mut buf = vec![0u8; input.framing.fixed_bytes];
        loop {
            match stream.read_exact(&mut buf).await {
                Ok(_) => {
                    frames += 1;
                    match transform(&route, &input, &output, &config.protocols, &buf) {
                        Ok(encoded) => {
                            udp.send_to(&encoded, target).await?;
                            println!(
                                "FRAME_ACCEPTED n={} input={} output={}",
                                frames,
                                hex(&buf),
                                hex(&encoded)
                            );
                        }
                        Err(reason) => {
                            rejected += 1;
                            println!(
                                "FRAME_REJECTED n={} rejected={} input={} reason={}",
                                frames,
                                rejected,
                                hex(&buf),
                                reason
                            );
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    println!("DISCONNECTED peer={} residual_bytes_dropped=true", peer);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {
                    println!("DISCONNECTED peer={} residual_bytes_dropped=true", peer);
                    break;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}
fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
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
            transform(r, i, o, &c.protocols, &[0x07, 0x01, 0x09]).unwrap(),
            vec![0x07, 0x00, 0x5A, 0x0A]
        );
        assert_eq!(
            transform(r, i, o, &c.protocols, &[0x07, 0xFF, 0xDD]).unwrap(),
            vec![0x07, 0x00, 0xA2, 0xFE]
        );
    }
    #[test]
    fn chunks_wait_and_contiguous() {
        let got = frame_from_chunks(&[&[7], &[1, 9, 7], &[0xff, 0xdd]], 3);
        assert_eq!(got, vec![vec![7, 1, 9], vec![7, 0xff, 0xdd]]);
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
        let err = validate_config(&c).unwrap_err().to_string();
        assert!(err.contains("routes[0].map") && err.contains("centi_c"));
    }
}
