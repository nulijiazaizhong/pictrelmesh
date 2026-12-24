mod registrations;
mod relay;
mod rendezvous;
mod web;

use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use mesh_protocol::*;
use sodiumoxide::crypto::box_;
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    net::{TcpListener, UdpSocket},
    sync::Semaphore,
    time::timeout,
};

struct Server {
    key: Secret,
    udp: UdpSocket,
    forced: bool,
    web_token: Option<String>,
    used: Mutex<registrations::Registrations>,
    peers: Mutex<HashMap<String, rendezvous::Peer>>,
    pending: Mutex<HashMap<Vec<u8>, rendezvous::Pending>>,
    tickets: Mutex<HashMap<Vec<u8>, relay::Ticket>>,
}

fn identity(path: &Path) -> Result<Secret> {
    if path.try_exists()? {
        return Secret::from_slice(&fs::read(path)?).context("Invalid server key");
    }
    let (_, sk) = box_::gen_keypair();
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path)?;
    f.write_all(&sk.0)?;
    f.sync_all()?;
    Ok(sk)
}

#[tokio::main]
async fn main() -> Result<()> {
    sodiumoxide::init().map_err(|_| anyhow::anyhow!("sodium init"))?;
    let port = std::env::var("MESH_BIND_PORT")
        .unwrap_or("21116".into())
        .parse::<u16>()?;
    anyhow::ensure!((1..65535).contains(&port));
    let signal = TcpListener::bind(("0.0.0.0", port)).await?;
    let media = TcpListener::bind(("0.0.0.0", port + 1)).await?;
    let server = Arc::new(Server {
        udp: UdpSocket::bind(("0.0.0.0", port)).await?,
        key: identity(Path::new("server.key"))?,
        forced: std::env::var("ALWAYS_USE_RELAY").is_ok_and(|v| v == "Y"),
        web_token: std::env::var("MESH_WEB_SHARE_TOKEN")
            .ok()
            .filter(|v| web::valid_token(v)),
        used: Mutex::new(registrations::Registrations::load()?),
        peers: Default::default(),
        pending: Default::default(),
        tickets: Default::default(),
    });
    println!(
        "PictrelMesh ready {port}/tcp+udp {}/tcp forced={}\nPublic key: {}",
        port + 1,
        server.forced,
        STANDARD.encode(server.key.public_key().0)
    );
    println!("Web sharing enabled: {}", server.web_token.is_some());
    let mut buffer = [0; 2048];
    let mut cleanup = tokio::time::interval(Duration::from_secs(5));
    let slots = Arc::new(Semaphore::new(1024));
    loop {
        let (socket, relay) = tokio::select! {
            r = signal.accept() => (r?.0, false),
            r = media.accept() => (r?.0, true),
            r = server.udp.recv_from(&mut buffer) => {
                let (n, addr) = r?;
                if let Ok(reply) = server.register(&buffer[..n],addr) {
                    server.udp.send_to(&reply,addr).await?;
                }
                continue;
            },
            _ = cleanup.tick() => {
                let now = Instant::now();
                server.peers.lock().unwrap().retain(|_,p| p.until>now);
                server.pending.lock().unwrap().retain(|_,p| p.until>now);
                server.tickets.lock().unwrap().retain(|_,t| t.until>now);
                continue;
            },
            _ = tokio::signal::ctrl_c() => break,
        };
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let shared = server.clone();
        tokio::spawn(async move {
            let _permit = permit;
            if !relay && timeout(Duration::from_secs(8), http_request(&socket)).await?? {
                if timeout(Duration::from_secs(8), web::is_upgrade(&socket)).await?? {
                    return shared.browser(socket).await;
                }
                return timeout(Duration::from_secs(10), serve_http(socket)).await?;
            }
            let mut stream = wire(socket)?;
            let msg = timeout(Duration::from_secs(8), recv(&mut stream)).await??;
            if msg.has_test_nat_request() {
                nat_reply(&mut stream).await
            } else if relay {
                shared.relay(stream, msg).await
            } else {
                timeout(Duration::from_secs(42), shared.control(stream, msg)).await?
            }
        });
    }
    Ok(())
}

async fn http_request(socket: &tokio::net::TcpStream) -> Result<bool> {
    let mut first = [0];
    Ok(socket.peek(&mut first).await? == 1 && first[0] == b'G')
}

async fn serve_http(mut socket: tokio::net::TcpStream) -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut request = [0; 4096];
    let mut used = 0;
    while used < request.len() {
        let n = socket.read(&mut request[used..]).await?;
        if n == 0 {
            return Ok(());
        }
        used += n;
        if request[..used].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let path = request[..used]
        .split(|&b| b == b' ')
        .nth(1)
        .unwrap_or_default();
    let page = if web::is_room_path(path) {
        web::asset(b"/")
    } else {
        web::asset(path)
    };
    if let Some((mime, body)) = page {
        let header = format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'none'\r\nConnection: close\r\n\r\n", body.len());
        socket.write_all(header.as_bytes()).await?;
        socket.write_all(body).await?;
    } else if request[..used].starts_with(b"GET /source.tar.gz HTTP/1.") {
        let mut file = tokio::fs::File::open("/usr/share/doc/pictrelmesh/source.tar.gz").await?;
        let size = file.metadata().await?.len();
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/gzip\r\nContent-Disposition: attachment; filename=PictrelMesh-source.tar.gz\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n").as_bytes()).await?;
        tokio::io::copy(&mut file, &mut socket).await?;
    } else {
        socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
            .await?;
    }
    Ok(())
}
