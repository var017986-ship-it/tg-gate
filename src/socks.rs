use crate::routes::Target;
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

type Result<T> = io::Result<T>;

async fn reject<T>(s: &mut (impl AsyncWrite + Unpin), code: u8) -> Result<T> {
    s.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    Err(io::Error::other("Запрос SOCKS5 отклонён"))
}

pub async fn accept(s: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> Result<Target> {
    if s.read_u8().await? != 5 {
        return Err(io::Error::other("Ожидается SOCKS5"));
    }
    let count = s.read_u8().await? as usize;
    let mut scratch = [0u8; 255];
    s.read_exact(&mut scratch[..count]).await?;
    if !scratch[..count].contains(&0) {
        s.write_all(&[5, 255]).await?;
        return Err(io::Error::other("Метод SOCKS5 не поддерживается"));
    }
    s.write_all(&[5, 0]).await?;
    let mut req = [0; 4];
    s.read_exact(&mut req).await?;
    if req[0] != 5 || req[2] != 0 {
        return reject(s, 1).await;
    }
    if req[1] != 1 {
        return reject(s, 7).await;
    }
    let ip = match req[3] {
        1 => Some(IpAddr::V4(Ipv4Addr::from(s.read_u32().await?))),
        4 => Some(IpAddr::V6(Ipv6Addr::from(s.read_u128().await?))),
        3 => {
            // Some SOCKS clients encode even literal IPs with ATYP=3.
            // Never perform DNS lookups on names supplied via SOCKS.
            let n = s.read_u8().await? as usize;
            s.read_exact(&mut scratch[..n]).await?;
            std::str::from_utf8(&scratch[..n])
                .ok()
                .and_then(|v| v.parse().ok())
        }
        _ => {
            return reject(s, 8).await;
        }
    };
    let port = s.read_u16().await?;
    let target = ip
        .and_then(Target::from_ip)
        .filter(|_| matches!(port, 80 | 443 | 5222));
    let Some(target) = target else {
        return reject(s, 2).await;
    };
    // Desktop waits for local CONNECT success before it emits the 64-byte
    // MTProto init. This accepts the local tunnel, not an upstream TCP dial.
    s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;
    async fn pair(req: &[u8]) -> (Vec<u8>, Option<Target>) {
        let (mut client, mut server) = duplex(512);
        client.write_all(req).await.unwrap();
        client.shutdown().await.unwrap();
        let result = accept(&mut server).await.ok();
        drop(server);
        let mut data = vec![];
        client.read_to_end(&mut data).await.unwrap();
        (data, result)
    }
    #[tokio::test]
    async fn rejects_external_destinations_and_unsupported_methods() {
        assert_eq!(pair(&[5, 1, 2]).await.0, [5, 255]);
        for (cmd, addr, port, code) in [
            (1, [1, 1, 1, 1], 443u16, 2),
            (3, [149, 154, 175, 50], 443, 7),
            (1, [149, 154, 175, 50], 22, 2),
        ] {
            let req = [&[5, 1, 0, 5, cmd, 0, 1][..], &addr, &port.to_be_bytes()].concat();
            let (response, t) = pair(&req).await;
            assert_eq!(response[3], code);
            assert!(t.is_none());
        }
        let mut req = vec![5, 1, 0, 5, 1, 0, 3, 12];
        req.extend_from_slice(b"telegram.org");
        req.extend([1, 187]);
        assert_eq!(pair(&req).await.0[3], 2);
    }
    #[tokio::test]
    async fn accepts_ipv6_and_ip_literals() {
        let mut req = vec![5, 1, 0, 5, 1, 0, 4];
        req.extend(
            "2001:b28:f23d:f003::a"
                .parse::<Ipv6Addr>()
                .unwrap()
                .octets(),
        );
        req.extend([1, 187]);
        assert_eq!(pair(&req).await.1.unwrap().guess, Some(3));
        let v4 = b"149.154.167.51";
        let mut req = vec![5, 2, 2, 0, 5, 1, 0, 3, v4.len() as u8];
        req.extend(v4);
        req.extend([0, 80]);
        assert_eq!(pair(&req).await.1.unwrap().guess, Some(2));
    }
}
