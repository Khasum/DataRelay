use std::{env, io, io::Write};
use tokio::{
    io::AsyncWriteExt,
    net::{TcpStream, UdpSocket},
    time::{sleep, Duration},
};

fn decode_hex(input: &str) -> Result<Vec<u8>, String> {
    let s: String = input
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != ',')
        .collect();
    if !s.len().is_multiple_of(2) {
        return Err(format!("odd hex length in '{input}'"));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| format!("invalid hex '{input}'")))
        .collect()
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|x| x == "--help" || x == "-h") {
        println!("relay-send --addr HOST:PORT --chunks HEX[,HEX...] [--chunks ...] [--udp]");
        return Ok(());
    }
    let mut addr = None;
    let mut udp = false;
    let mut chunks = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--addr" => {
                i += 1;
                addr = args.get(i).cloned();
            }
            "--chunks" => {
                i += 1;
                let value = args.get(i).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--chunks value missing")
                })?;
                for part in value.split('|') {
                    chunks.push(
                        decode_hex(part)
                            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?,
                    );
                }
            }
            "--udp" => udp = true,
            x => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown argument {x}"),
                ))
            }
        }
        i += 1;
    }
    let addr =
        addr.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "--addr is required"))?;
    if chunks.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "at least one --chunks is required",
        ));
    }
    if udp {
        let socket = UdpSocket::bind("0.0.0.0:0").await?;
        for (n, chunk) in chunks.iter().enumerate() {
            socket.send_to(chunk, &addr).await?;
            println!(
                "sent datagram={} bytes={} hex={}",
                n + 1,
                chunk.len(),
                chunk
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            io::stdout().flush()?;
            sleep(Duration::from_millis(30)).await;
        }
        return Ok(());
    }
    let mut stream = None;
    for _ in 0..50 {
        match TcpStream::connect(&addr).await {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(_) => sleep(Duration::from_millis(100)).await,
        }
    }
    let mut stream = stream.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            format!("could not connect to {addr}"),
        )
    })?;
    for (n, chunk) in chunks.iter().enumerate() {
        stream.write_all(chunk).await?;
        stream.flush().await?;
        println!(
            "sent chunk={} bytes={} hex={}",
            n + 1,
            chunk.len(),
            chunk
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        io::stdout().flush()?;
        sleep(Duration::from_millis(30)).await;
    }
    Ok(())
}
