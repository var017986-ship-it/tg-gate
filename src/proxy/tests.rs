use super::*;
use crate::{routes::Target, transport::tests::client};
use aes::cipher::StreamCipher;
use std::{
    io::{Read, Write},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio_tungstenite::{accept_hdr_async, client_async, tungstenite::handshake::server::Response};

#[test]
fn never_dial_original_or_private_ips() {
    let dst = "149.154.167.51".parse().unwrap();
    for bad in [
        "149.154.167.51:443",
        "[::ffff:149.154.167.51]:443",
        "127.0.0.1:443",
        "192.168.10.1:443",
        "[::1]:443",
    ] {
        assert!(!permitted(&bad.parse().unwrap(), dst));
    }
    assert!(permitted(&"149.154.167.99:443".parse().unwrap(), dst));
}

#[test]
fn request_headers() {
    let dc = Target::from_ip("149.154.167.51".parse().unwrap())
        .unwrap()
        .resolve(2)
        .unwrap();
    let routes = dc.endpoints(None);
    let req = handshake(&routes[1]).unwrap();
    assert_eq!(req.uri(), "wss://zws2.web.telegram.org/apiws");
    assert_eq!(req.headers()["origin"], "https://telegram.org");
    assert_eq!(req.headers()["sec-websocket-protocol"], "binary");
}

#[tokio::test]
async fn alternate_front_preserves_hostname_and_never_uses_the_socks_target() {
    let front = crate::routes::ALTERNATE_FRONT;
    for id in [1, 2, 3, 4, 5, 203] {
        for media in [false, true] {
            let routes = Dc { id, media }.endpoints(None);
            if !matches!(id, 2 | 4) {
                assert!(routes.iter().all(|r| r.front.is_none()));
                continue;
            }
            let first = &routes[0];
            let req = handshake(first).unwrap();
            let suffix = if media { "-1" } else { "" };
            assert_eq!(
                req.headers()["host"],
                format!("kws{id}{suffix}.web.telegram.org")
            );
            assert_eq!(
                addresses(first, "149.154.167.51".parse().unwrap())
                    .await
                    .unwrap(),
                vec![SocketAddr::from((front, 443))]
            );
            assert!(addresses(first, IpAddr::V4(front)).await.is_err());
            assert!(
                addresses(first, IpAddr::V6(front.to_ipv6_mapped()))
                    .await
                    .is_err()
            );
        }
    }
}

#[test]
fn shutdown_releases_socket_and_pending_connections() {
    let stats = Arc::new(Stats::default());
    let p = Proxy::start(0, None, stats.clone()).unwrap();
    let port = p.port;
    assert!(Proxy::start(port, None, stats.clone()).is_err());
    let mut c = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    c.write_all(&[5, 1, 0]).unwrap();
    let mut out = [0; 2];
    c.read_exact(&mut out).unwrap();
    assert_eq!(out, [5, 0]);
    drop(p);
    match c.read(&mut out) {
        Ok(n) => assert_eq!(n, 0),
        Err(e) => assert!(client_closed(&e)),
    }
    let _restarted = Proxy::start(port, None, stats).unwrap();
}

#[tokio::test]
async fn cdn_worker_handshake_and_binary_relay() {
    let listen = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut app = TcpStream::connect(listen.local_addr().unwrap())
        .await
        .unwrap();
    let (inbound, _) = listen.accept().await.unwrap();
    let (local, remote) = tokio::io::duplex(8192);
    let worker = Worker::parse("relay.example").unwrap();
    let dc = Target::from_ip("91.105.192.100".parse().unwrap())
        .unwrap()
        .resolve(203)
        .unwrap();
    let req = handshake(&dc.endpoints(worker.as_ref())[0]).unwrap();
    let mock = accept_hdr_async(remote, |req: &Request<()>, mut res: Response| {
        assert_eq!(req.headers()["host"], "relay.example");
        assert_eq!(
            req.uri().path_and_query().unwrap(),
            "/apiws?dst=91.105.192.100&dc=203"
        );
        assert_eq!(req.headers()["sec-websocket-protocol"], "binary");
        res.headers_mut()
            .insert("Sec-WebSocket-Protocol", HeaderValue::from_static("binary"));
        Ok(res)
    });
    let (upstream, server) = tokio::join!(client_async(req, local), mock);
    let (ws, _) = upstream.unwrap();
    let mut peer = server.unwrap();
    let (init, mut enc, _) = client(203, 0xef);
    let mut bytes = [1, 44, 55, 66, 77, 2, 1, 2, 3, 4, 5, 6, 7, 8];
    enc.apply_keystream(&mut bytes);
    let stats = Arc::new(Stats::default());
    let shared = stats.clone();
    let job = tokio::spawn(async move {
        relay(inbound, ws, init, Framing::parse(&init).unwrap(), &shared).await
    });
    let interaction = async {
        app.write_all(&bytes[..2]).await.unwrap();
        tokio::task::yield_now().await;
        app.write_all(&bytes[2..]).await.unwrap();
        for expected in [&init[..], &bytes[..5], &bytes[5..]] {
            let frame = peer.next().await.unwrap().unwrap();
            assert!(frame.is_binary());
            assert_eq!(frame.into_data(), expected);
        }
        peer.send(Message::binary(vec![1, 2, 3])).await.unwrap();
        peer.send(Message::binary(vec![4, 5])).await.unwrap();
        let mut reply = [0; 5];
        app.read_exact(&mut reply).await.unwrap();
        assert_eq!(reply, [1, 2, 3, 4, 5]);
        peer.close(None).await.unwrap();
        job.await.unwrap().unwrap();
        assert_eq!(stats.bytes(), (78, 5));
    };
    timeout(Duration::from_secs(3), interaction).await.unwrap();
}

fn pq_probe(port: u16, dc: i16, ip: [u8; 4]) -> io::Result<()> {
    let mut s = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    s.set_read_timeout(Some(Duration::from_secs(12)))?;
    s.write_all(&[5, 1, 0])?;
    let mut method = [0; 2];
    s.read_exact(&mut method)?;
    assert_eq!(method, [5, 0]);
    s.write_all(&[5, 1, 0, 1])?;
    s.write_all(&ip)?;
    s.write_all(&443u16.to_be_bytes())?;
    let mut result = [0; 10];
    s.read_exact(&mut result)?;
    assert_eq!(&result[..2], &[5, 0]);
    let (init, mut tx, mut rx) = client(dc, 0xef);
    // MTProto req_pq_multi. Only the public, unauthenticated first exchange.
    let nonce = rand::random::<[u8; 16]>();
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let id =
        (((timestamp.as_secs() as u128) << 32) | ((timestamp.subsec_nanos() as u128) << 2)) as u64;
    let mut pkt = vec![10];
    pkt.extend([0; 8]);
    pkt.extend(id.to_le_bytes());
    pkt.extend(20u32.to_le_bytes());
    pkt.extend(0xbe7e8ef1u32.to_le_bytes());
    pkt.extend(nonce);
    tx.apply_keystream(&mut pkt);
    s.write_all(&init)?;
    s.write_all(&pkt)?;
    let mut response = [0; 41];
    s.read_exact(&mut response)?;
    rx.apply_keystream(&mut response);
    assert_eq!(
        &response[21..25],
        &0x05162463u32.to_le_bytes(),
        "expected resPQ"
    );
    assert_eq!(&response[25..], &nonce, "wrong nonce");
    Ok(())
}

pub(super) fn source_ip() -> Option<Ipv4Addr> {
    std::env::var("TG_GATE_TEST_SOURCE").ok().map(|ip| {
        ip.parse()
            .expect("TG_GATE_TEST_SOURCE must be a local IPv4 address")
    })
}

#[test]
#[ignore = "uses the official production WSS endpoints without an account"]
fn live_dc_probe() {
    let stats = Arc::new(Stats::default());
    let p = Proxy::start(0, None, stats.clone()).unwrap();
    let mut failed = vec![];
    let all = [
        (1, [149, 154, 175, 50]),
        (2, [149, 154, 167, 51]),
        (3, [149, 154, 175, 100]),
        (4, [149, 154, 167, 91]),
        (5, [149, 154, 171, 5]),
        (-2, [149, 154, 167, 220]),
        (-4, [149, 154, 167, 220]),
    ];
    let direct = [
        (2, [149, 154, 167, 51]),
        (4, [149, 154, 167, 91]),
        (-2, [149, 154, 167, 51]),
        (-4, [149, 154, 167, 91]),
    ];
    let bound = source_ip().is_some();
    for &(dc, ip) in if bound { &direct[..] } else { &all[..] } {
        match pq_probe(p.port, dc, ip) {
            Ok(()) => eprintln!("DC{dc} resPQ OK"),
            Err(e) => {
                eprintln!("DC{dc} failed {e}");
                failed.push(dc);
            }
        }
    }
    for ev in stats.session().events.iter().rev() {
        eprintln!("{}", ev.message);
    }
    assert!(failed.is_empty(), "{failed:?}");
    if bound {
        let count = stats
            .session()
            .events
            .iter()
            .filter(|e| e.message.contains("149.154.167.220 · WSS открыт"))
            .count();
        assert_eq!(count, direct.len());
    }
}
