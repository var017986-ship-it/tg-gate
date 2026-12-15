use std::net::{IpAddr, Ipv4Addr};
use url::{Host, Url};

// DNS for both kws and zws can point at the same unreachable web server.
// The alternative Telegram frontend serves only the DC2 and DC4 hostnames.
pub(crate) const ALTERNATE_FRONT: Ipv4Addr = Ipv4Addr::new(149, 154, 167, 220);

/// Some Telegram networks contain more than one DC. Use a transport hint
/// only after checking that the requested address belongs to Telegram.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub ip: IpAddr,
    pub guess: Option<u16>,
}

impl Target {
    pub fn from_ip(ip: IpAddr) -> Option<Self> {
        let ip = ip.to_canonical();
        // core.telegram.org/resources/cidr.txt + the Desktop bootstrap IP.
        let guess = match ip {
            IpAddr::V4(v4) => match v4.octets() {
                [149, 154, 175, 100..=117] => Some(3),
                [149, 154, 175, ..] => Some(1),
                [149, 154, 167, 90..=92] => Some(4),
                [149, 154, 171, ..] => Some(5),
                [149, 154, 160..=163, _] => Some(1),
                [149, 154, 164..=167, _] | [95, 161, 76, 100] => Some(2),
                [149, 154, 168..=170, _] => Some(5),
                [149, 154, 172..=174, _] => None,
                [91, 105, 192..=193, _] => Some(203),
                [91, 108, 56..=59, _] => Some(5),
                [91, 108, 12..=15, _] => Some(4),
                [91, 108, 8..=11, _] => Some(3),
                [91, 108, 4..=7 | 16..=23, _] | [185, 76, 151, _] => None,
                _ => return None,
            },
            IpAddr::V6(v6) => match v6.segments() {
                [0x2001, 0x67c, 0x4e8, subnet, ..]
                | [0x2001, 0xb28, 0xf23c | 0xf23d | 0xf23f, subnet, ..]
                | [0x2a0a, 0xf280, _, subnet, ..] => match subnet {
                    0xf001..=0xf005 | 0xf0cb => Some(subnet - 0xf000),
                    _ => None,
                },
                _ => return None,
            },
        };
        Some(Self { ip, guess })
    }

    pub fn resolve(self, hint: i16) -> Option<Dc> {
        let id = match (self.guess, hint.unsigned_abs()) {
            (Some(203), _) => 203,
            (_, id @ (1..=5 | 203)) => id,
            (_, 10001..=10005) => return None, // Keep test accounts off production DCs.
            // Some clients leave these two bytes random outside MTProxy.
            (guess, _) => guess?,
        };
        Some(Dc {
            id,
            media: (-5..=-1).contains(&hint) && id != 203,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Dc {
    pub id: u16,
    pub media: bool,
}

impl Dc {
    pub fn label(self) -> String {
        match (self.id, self.media) {
            (203, _) => "CDN 203".into(),
            (n, true) => format!("DC{n} · медиа"),
            (n, false) => format!("DC{n}"),
        }
    }

    pub fn endpoints(self, worker: Option<&Worker>) -> Vec<Endpoint> {
        let mut routes = vec![];
        let id = self.id;
        let (alias, dst) = match id {
            1 => ("pluto", "149.154.175.50"),
            2 => ("venus", "149.154.167.51"),
            3 => ("aurora", "149.154.175.100"),
            4 => ("vesta", "149.154.167.91"),
            5 => ("flora", "149.154.171.5"),
            203 => ("", "91.105.192.100"),
            _ => return routes,
        };
        // DC203 has separate keys and must never be silently mapped to DC2.
        if id != 203 || worker.is_none() {
            let mut names = vec![format!("zws{id}"), format!("kws{id}")];
            if self.media && id != 203 {
                names.splice(0..0, [format!("kws{id}-1"), format!("zws{id}-1")]);
            }
            if !alias.is_empty() {
                names.push(alias.to_owned());
            }
            for name in names {
                routes.push(Endpoint {
                    host: format!("{name}.web.telegram.org"),
                    path: "/apiws".into(),
                    name,
                    front: None,
                });
            }
            if matches!(id, 2 | 4) {
                let suffix = if self.media { "-1" } else { "" };
                // Try another SNI on the same reachable frontend after giving
                // ordinary DNS one chance. A stalled TCP connection is common.
                for (index, prefix) in [(0, "kws"), (2, "zws")] {
                    let name = format!("{prefix}{id}{suffix}");
                    routes.insert(
                        index,
                        Endpoint {
                            host: format!("{name}.web.telegram.org"),
                            path: "/apiws".into(),
                            name: format!("{name} · {ALTERNATE_FRONT}"),
                            front: Some(ALTERNATE_FRONT),
                        },
                    );
                }
            }
        }
        if let Some(worker) = worker {
            routes.push(Endpoint {
                host: worker.host.clone(),
                path: format!("{}?dst={dst}&dc={id}", worker.path),
                name: "Worker".into(),
                front: None,
            });
        }
        routes
    }
}

#[derive(Debug)]
pub(crate) struct Endpoint {
    pub front: Option<Ipv4Addr>,
    pub host: String,
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Worker {
    host: String,
    path: String,
}

impl Worker {
    pub fn parse(raw: &str) -> Result<Option<Self>, &'static str> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(None);
        }
        const ERR: &str = "Укажите домен Worker или WSS URL без логина и параметров.";
        if raw.len() > 512
            || raw.contains(['@', '\\'])
            || raw.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(ERR);
        }
        let url = if raw.contains("://") {
            Url::parse(raw)
        } else {
            Url::parse(&format!("wss://{raw}"))
        }
        .map_err(|_| ERR)?;
        let Some(Host::Domain(host)) = url.host() else {
            return Err(ERR);
        };
        if !matches!(url.scheme(), "https" | "wss")
            || url.port().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !host.contains('.')
            || host.len() > 253
            || host.split('.').any(|s| {
                s.is_empty()
                    || s.len() > 63
                    || s.starts_with('-')
                    || s.ends_with('-')
                    || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
        {
            return Err(ERR);
        }
        let path = match url.path() {
            "/" => "/apiws",
            path => path,
        };
        Ok(Some(Self {
            host: host.to_owned(),
            path: path.to_owned(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target(ip: &str) -> Target {
        Target::from_ip(ip.parse().unwrap()).unwrap()
    }

    #[test]
    fn addresses_and_shared_subnets() {
        for (ip, id) in [
            ("149.154.175.50", 1),
            ("149.154.167.51", 2),
            ("95.161.76.100", 2),
            ("149.154.175.100", 3),
            ("149.154.167.91", 4),
            ("149.154.171.5", 5),
            ("91.105.192.100", 203),
            ("::ffff:149.154.167.91", 4),
            ("2001:b28:f23d:f001::a", 1),
            ("2001:67c:4e8:f004::a", 4),
            ("2001:b28:f23f:f005::a", 5),
        ] {
            let dc = target(ip).resolve(0).unwrap();
            assert_eq!(dc.id, id);
            let routes: Vec<_> = dc
                .endpoints(None)
                .into_iter()
                .filter(|route| route.front.is_none())
                .collect();
            assert_eq!(routes[0].host, format!("zws{id}.web.telegram.org"));
            assert_eq!(routes[1].name, format!("kws{id}"));
        }
        assert_eq!(
            target("149.154.167.220")
                .resolve(-4)
                .unwrap()
                .endpoints(None)[0]
                .host,
            "kws4-1.web.telegram.org"
        );
        assert!(target("91.108.4.2").resolve(0).is_none());
        assert_eq!(
            target("149.154.167.91").resolve(-31415),
            Some(Dc {
                id: 4,
                media: false
            })
        );
        assert!(target("149.154.175.50").resolve(10001).is_none());
        for ip in [
            "127.0.0.1",
            "::1",
            "91.108.60.1",
            "149.154.159.255",
            "149.154.176.1",
            "91.105.194.1",
            "2001:b28:f23e::1",
            "95.161.76.101",
        ] {
            assert!(Target::from_ip(ip.parse().unwrap()).is_none());
        }
    }

    #[test]
    fn only_known_routes_for_any_hint() {
        let t = target("149.154.175.50");
        for hint in i16::MIN..=i16::MAX {
            if let Some(dc) = t.resolve(hint) {
                assert!(matches!(dc.id, 1..=5 | 203));
                assert_eq!(dc.media, dc.id != 203 && hint == -(dc.id as i16));
            }
        }
    }

    #[test]
    fn worker_is_optional_and_validated() {
        for bad in [
            "ws://test.org",
            "test.org:80",
            "1.2.3.4",
            "localhost",
            "a.b#foo",
            "bad host.org",
            "https://user@a.b/",
            "a.b?dst=1",
            "-abc.def",
        ] {
            assert!(Worker::parse(bad).is_err(), "{bad}");
        }
        assert!(Worker::parse("  ").unwrap().is_none());
        let w = Worker::parse("my.workers.dev").unwrap();
        let routes = target("91.105.192.100")
            .resolve(2)
            .unwrap()
            .endpoints(w.as_ref());
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].path, "/apiws?dst=91.105.192.100&dc=203");
        let w = Worker::parse("https://test.example/relay").unwrap();
        let routes = target("149.154.175.100")
            .resolve(3)
            .unwrap()
            .endpoints(w.as_ref());
        assert_eq!(
            routes.last().unwrap().path,
            "/relay?dst=149.154.175.100&dc=3"
        );
    }
}
