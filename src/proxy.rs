use crate::{
    routes::{Dc, Endpoint, Worker},
    socks,
    stats::Stats,
    transport::{Framing, MAX_PACKET},
};
use futures_util::{SinkExt, StreamExt, stream::FuturesUnordered};
use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream, lookup_host},
    runtime::Runtime,
    sync::oneshot,
    task::JoinSet,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, client_async_tls_with_config,
    tungstenite::{
        Message,
        client::IntoClientRequest,
        http::{HeaderValue, Request},
        protocol::WebSocketConfig,
    },
};

const LIMIT: usize = 96;
type WebSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

static TLS: LazyLock<Arc<rustls::ClientConfig>> = LazyLock::new(|| {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // Keep the statically linked MinGW build on ring (classical TLS key exchange).
    #[expect(
        deprecated,
        reason = "rustls 0.23 marks ring as lacking post-quantum key exchange"
    )]
    let provider = rustls::crypto::ring::default_provider();
    Arc::new(
        rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .expect("ring supports TLS 1.2 and TLS 1.3")
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
});

pub struct Proxy {
    pub port: u16,
    shutdown: Option<oneshot::Sender<()>>,
    runtime: Option<Runtime>,
}

impl Proxy {
    pub fn start(port: u16, worker: Option<Worker>, stats: Arc<Stats>) -> io::Result<Self> {
        let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let port = socket.local_addr()?.port();
        socket.set_nonblocking(true)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let listener = {
            let _guard = runtime.enter();
            TcpListener::from_std(socket)?
        };
        let (shutdown, mut stop) = oneshot::channel();
        stats.record(format!("SOCKS5 запущен на 127.0.0.1:{port}"), false);
        runtime.spawn(async move {
            let mut tasks = JoinSet::new();
            loop {
                let incoming = tokio::select! {
                    biased;
                    _ = &mut stop => break,
                    Some(_) = tasks.join_next(), if !tasks.is_empty() => continue,
                    incoming = listener.accept(), if tasks.len() < LIMIT => incoming,
                };
                let Ok((client, _)) = incoming else {
                    stats.record("Ошибка приёма соединения SOCKS5", true);
                    sleep(Duration::from_millis(300)).await;
                    continue;
                };
                let stats = stats.clone();
                let worker = worker.clone();
                tasks.spawn(async move {
                    if let Err(err) = serve(client, worker.as_ref(), &stats).await
                        && !client_closed(&err)
                    {
                        stats.record(err.to_string(), true);
                    }
                });
            }
        });
        Ok(Self {
            port,
            shutdown: Some(shutdown),
            runtime: Some(runtime),
        })
    }
}
impl Drop for Proxy {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(runtime) = self.runtime.take() {
            // Dropping the runtime also cancels all in-flight relays. A slow
            // system DNS lookup must not keep the UI blocked during shutdown.
            runtime.shutdown_timeout(Duration::from_millis(300));
        }
    }
}

fn client_closed(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
    )
}

async fn serve(mut client: TcpStream, worker: Option<&Worker>, stats: &Stats) -> io::Result<()> {
    client.set_nodelay(true)?;
    let mut init = [0u8; 64];
    let target = timeout(Duration::from_secs(10), async {
        let target = socks::accept(&mut client).await?;
        client.read_exact(&mut init).await?;
        Ok::<_, io::Error>(target)
    })
    .await??;
    let framing = Framing::parse(&init)?;
    let dc = target
        .resolve(framing.hint)
        .ok_or_else(|| io::Error::other("Неизвестный дата-центр"))?;
    stats.record(format!("{} · подключение по WSS", dc.label()), false);
    let (ws, route) = connect(dc, target.ip, worker, stats).await?;
    let _active = stats.active(dc.id);
    stats.record(
        format!("{} · {} · WSS открыт", dc.label(), route.name),
        false,
    );
    if let Err(err) = relay(client, ws, init, framing, stats).await
        && !client_closed(&err)
    {
        stats.record(
            format!("{} · {} · туннель прерван", dc.label(), route.name),
            true,
        );
    }
    Ok(())
}

fn permitted(addr: &SocketAddr, original: IpAddr) -> bool {
    let ip = addr.ip().to_canonical();
    if ip == original.to_canonical() || ip.is_loopback() || ip.is_multicast() || ip.is_unspecified()
    {
        return false;
    }
    match ip {
        IpAddr::V4(v) => {
            !(v.is_private() || v.is_link_local() || v.is_broadcast() || v.octets()[0] == 0)
        }
        IpAddr::V6(v) => !(v.is_unicast_link_local() || v.is_unique_local()),
    }
}

fn handshake(route: &Endpoint) -> io::Result<Request<()>> {
    let mut request = format!("wss://{}{}", route.host, route.path)
        .into_client_request()
        .map_err(io::Error::other)?;
    request
        .headers_mut()
        .insert("Origin", HeaderValue::from_static("https://telegram.org"));
    request
        .headers_mut()
        .insert("Sec-WebSocket-Protocol", HeaderValue::from_static("binary"));
    Ok(request)
}

async fn addresses(route: &Endpoint, original: IpAddr) -> Result<Vec<SocketAddr>, &'static str> {
    let mut endpoints = if let Some(front) = route.front {
        vec![SocketAddr::from((front, 443))]
    } else {
        lookup_host((route.host.as_str(), 443))
            .await
            .map_err(|_| "DNS")?
            .collect()
    };
    endpoints.retain(|a| permitted(a, original));
    if endpoints.is_empty() {
        return Err("нет подходящих адресов");
    }
    Ok(endpoints)
}

async fn open_socket(endpoints: &[SocketAddr]) -> io::Result<TcpStream> {
    // Only the account-free integration test can select a source interface.
    #[cfg(test)]
    if let Some(source) = tests::source_ip() {
        let addr = endpoints
            .iter()
            .find(|x| x.is_ipv4())
            .ok_or(io::ErrorKind::AddrNotAvailable)?;
        let socket = tokio::net::TcpSocket::new_v4()?;
        socket.bind((source, 0).into())?;
        let stream = socket.connect(*addr).await?;
        assert_eq!(stream.local_addr()?.ip(), IpAddr::V4(source));
        return Ok(stream);
    }
    TcpStream::connect(endpoints).await
}

async fn dial(route: &Endpoint, original: IpAddr) -> Result<WebSocket, &'static str> {
    // Only the TCP destination changes. Host, SNI and certificate verification
    // must use the official hostname for the selected data centre.
    let req = handshake(route).map_err(|_| "URL")?;
    let endpoints = addresses(route, original).await?;
    let socket = open_socket(&endpoints).await.map_err(|_| "TCP")?;
    let _ = socket.set_nodelay(true);
    let config = WebSocketConfig::default()
        .read_buffer_size(16 * 1024)
        .write_buffer_size(16 * 1024)
        .max_frame_size(Some(MAX_PACKET + 64))
        .max_message_size(Some(MAX_PACKET + 64));
    let tls = Connector::Rustls(TLS.clone());
    let (ws, response) = client_async_tls_with_config(req, socket, Some(config), Some(tls))
        .await
        .map_err(|_| "TLS или WebSocket")?;
    if response
        .headers()
        .get("Sec-WebSocket-Protocol")
        .map(HeaderValue::as_bytes)
        != Some(&b"binary"[..])
    {
        return Err("нет подпротокола binary");
    }
    Ok(ws)
}

async fn attempt(
    route: Endpoint,
    ip: IpAddr,
    delay: Duration,
) -> (Endpoint, Result<WebSocket, &'static str>) {
    if !delay.is_zero() {
        sleep(delay).await;
    }
    let result = timeout(Duration::from_millis(3400), dial(&route, ip))
        .await
        .unwrap_or(Err("тайм-аут"));
    (route, result)
}

async fn connect(
    dc: Dc,
    ip: IpAddr,
    worker: Option<&Worker>,
    stats: &Stats,
) -> io::Result<(WebSocket, Endpoint)> {
    let mut routes = dc.endpoints(worker);
    let backup = worker.and_then(|_| routes.pop());
    // Start alternatives in a staggered race. Dropping the losing futures
    // closes their sockets before a single MTProto byte has been sent.
    let mut pending = FuturesUnordered::new();
    let candidates = routes.into_iter().filter(|r| {
        r.front
            .is_none_or(|front| IpAddr::V4(front) != ip.to_canonical())
    });
    for (i, route) in candidates.enumerate() {
        pending.push(attempt(route, ip, Duration::from_millis(300 * i as u64)));
    }
    while let Some((route, result)) = pending.next().await {
        match result {
            Ok(ws) => return Ok((ws, route)),
            Err(e) => stats.record(format!("{} · {} · {e}", dc.label(), route.name), true),
        }
    }
    if let Some(route) = backup {
        let (route, result) = attempt(route, ip, Duration::ZERO).await;
        match result {
            Ok(ws) => return Ok((ws, route)),
            Err(e) => stats.record(format!("{} · Worker · {e}", dc.label()), true),
        }
    }
    Err(io::Error::other(if dc.id == 203 && worker.is_none() {
        "CDN 203 недоступен. Укажите резервный Worker.".into()
    } else {
        format!("{} · маршруты WSS недоступны", dc.label())
    }))
}

async fn relay<S: AsyncRead + AsyncWrite + Unpin>(
    client: TcpStream,
    mut ws: WebSocketStream<S>,
    init: [u8; 64],
    mut framing: Framing,
    stats: &Stats,
) -> io::Result<()> {
    ws.send(Message::binary(init.to_vec()))
        .await
        .map_err(io::Error::other)?;
    stats.upload(init.len());
    let (mut send, mut receive) = ws.split();
    let (reader, mut writer) = client.into_split();
    let mut reader = BufReader::with_capacity(16 * 1024, reader);
    let upstream = async {
        loop {
            let packet = framing.read(&mut reader).await?;
            let n = packet.len();
            send.send(Message::binary(packet))
                .await
                .map_err(io::Error::other)?;
            stats.upload(n);
        }
    };
    let downstream = async {
        while let Some(msg) = receive.next().await {
            match msg.map_err(io::Error::other)? {
                Message::Binary(bytes) => {
                    writer.write_all(&bytes).await?;
                    stats.download(bytes.len());
                }
                Message::Close(_) => break,
                // tungstenite handles ping/pong automatically on the next poll.
                Message::Ping(_) | Message::Pong(_) => {}
                _ => return Err(io::Error::other("Ожидался двоичный кадр")),
            }
        }
        Ok(())
    };
    tokio::select! { result=upstream=>result, result=downstream=>result }
}

#[cfg(test)]
mod tests;
