use std::{env, io, io::Write, net::SocketAddr, time::Duration};
use tokio::{net::UdpSocket, time::timeout};

#[tokio::main]
async fn main() -> io::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|x| x == "--help" || x == "-h") {
        println!("relay-recv --bind HOST:PORT --count N [--timeout-ms N]");
        return Ok(());
    }
    let mut bind = None;
    let mut count = 1usize;
    let mut timeout_ms = 3000u64;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bind" => {
                i += 1;
                bind = args.get(i).cloned();
            }
            "--count" => {
                i += 1;
                count = args.get(i).and_then(|x| x.parse().ok()).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "invalid --count")
                })?;
            }
            "--timeout-ms" => {
                i += 1;
                timeout_ms = args.get(i).and_then(|x| x.parse().ok()).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "invalid --timeout-ms")
                })?;
            }
            x => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown argument {x}"),
                ))
            }
        }
        i += 1;
    }
    let bind: SocketAddr = bind
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "--bind is required"))?
        .parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid socket address"))?;
    let socket = UdpSocket::bind(bind).await?;
    println!("READY udp={}", bind);
    io::stdout().flush()?;
    let mut buf = vec![0u8; 64 * 1024];
    for n in 1..=count {
        let (len, peer) = timeout(
            Duration::from_millis(timeout_ms),
            socket.recv_from(&mut buf),
        )
        .await
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!("timeout waiting for datagram {n}/{count}"),
            )
        })??;
        println!(
            "RECV n={} peer={} bytes={} hex={}",
            n,
            peer,
            len,
            buf[..len]
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        io::stdout().flush()?;
    }
    Ok(())
}
