//! The pairing code: where the server is, how to recognise it, and a secret
//! that works once.
//!
//! `yappr://192.168.1.20:7411/3Fk9-…`. After the slash, in groups of four:
//! the first half of the certificate's fingerprint, the secret, and the
//! server's other addresses. Codes from before have a name in the first place.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const VERSION: u8 = 1;
/// Half of SHA-256. Finding another certificate that matches is still out of
/// reach, and the code stays short enough to handle.
pub const FINGERPRINT: usize = 16;
pub const SECRET: usize = 10;

#[derive(Clone, PartialEq, Eq)]
pub struct Code {
    /// `host:port`, the best one first.
    pub addresses: Vec<String>,
    pub fingerprint: [u8; FINGERPRINT],
    pub secret: [u8; SECRET],
}

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Code({:?})", self.addresses)
    }
}

pub fn address(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

impl Code {
    /// Every address has the same port. Without one there is no code, since
    /// nobody could use it.
    pub fn new(
        addresses: &[IpAddr],
        port: u16,
        fingerprint: &[u8; 32],
        secret: [u8; SECRET],
    ) -> Option<Self> {
        if addresses.is_empty() {
            return None;
        }
        let hosts = addresses.iter().map(IpAddr::to_string);
        let mut short = [0; FINGERPRINT];
        short.copy_from_slice(&fingerprint[..FINGERPRINT]);
        Some(Self {
            addresses: hosts.map(|h| address(&h, port)).collect(),
            fingerprint: short,
            secret,
        })
    }

    pub fn parse(text: &str) -> Option<Self> {
        // Chat apps like to add line breaks and spaces.
        let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let rest = text.strip_prefix("yappr://")?;
        let (first, payload) = rest.split_once('/')?;
        let (host, port) = first.rsplit_once(':')?;
        let port: u16 = port.parse().ok()?;
        let named = !host.is_empty()
            && host.len() <= 253
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.:[]".contains(c));
        if !named || payload.len() > 400 {
            return None;
        }
        let bytes = bs58::decode(payload.replace('-', ""))
            .with_check(None)
            .into_vec()
            .ok()?;
        let (version, rest) = bytes.split_first()?;
        if *version != VERSION {
            return None;
        }
        let (fingerprint, rest) = rest.split_first_chunk()?;
        let (secret, mut rest) = rest.split_first_chunk()?;
        let mut addresses = vec![first.to_owned()];
        while let Some((kind, tail)) = rest.split_first() {
            let ip = match kind {
                4 => {
                    let (ip, tail) = tail.split_first_chunk::<4>()?;
                    rest = tail;
                    IpAddr::V4(Ipv4Addr::from(*ip))
                }
                6 => {
                    let (ip, tail) = tail.split_first_chunk::<16>()?;
                    rest = tail;
                    IpAddr::V6(Ipv6Addr::from(*ip))
                }
                _ => return None,
            };
            addresses.push(address(&ip.to_string(), port));
        }
        Some(Self {
            addresses,
            fingerprint: *fingerprint,
            secret: *secret,
        })
    }
}

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut bytes = vec![VERSION];
        bytes.extend(self.fingerprint);
        bytes.extend(self.secret);
        for other in &self.addresses[1..] {
            match other.parse::<std::net::SocketAddr>().map(|a| a.ip()) {
                Ok(IpAddr::V4(ip)) => {
                    bytes.push(4);
                    bytes.extend(ip.octets());
                }
                Ok(IpAddr::V6(ip)) => {
                    bytes.push(6);
                    bytes.extend(ip.octets());
                }
                Err(_) => {}
            }
        }
        let text = bs58::encode(bytes).with_check().into_string();
        let groups: Vec<&str> = text
            .as_bytes()
            .chunks(4)
            .filter_map(|c| std::str::from_utf8(c).ok())
            .collect();
        write!(f, "yappr://{}/{}", self.addresses[0], groups.join("-"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> Code {
        with(&["192.168.1.20", "10.0.0.5", "fd00::1"]).unwrap()
    }

    fn with(addresses: &[&str]) -> Option<Code> {
        let addresses: Vec<_> = addresses.iter().map(|a| a.parse().unwrap()).collect();
        Code::new(&addresses, 7411, &[7; 32], [9; SECRET])
    }

    #[test]
    fn a_code_survives_being_copied() {
        let text = code().to_string();
        assert!(text.starts_with("yappr://192.168.1.20:7411/"), "{text}");
        assert_eq!(Code::parse(&text), Some(code()));
        let mangled = format!("  {}\n {} ", &text[..30], &text[30..]);
        assert_eq!(Code::parse(&mangled), Some(code()));
        assert_eq!(
            code().addresses,
            ["192.168.1.20:7411", "10.0.0.5:7411", "[fd00::1]:7411"]
        );
    }

    #[test]
    fn a_network_with_only_ipv6_works_too() {
        let code = with(&["fd00::1"]).unwrap();
        assert!(code.to_string().starts_with("yappr://[fd00::1]:7411/"));
        assert_eq!(Code::parse(&code.to_string()), Some(code));
    }

    #[test]
    fn there_is_no_code_without_a_network() {
        assert_eq!(with(&[]), None);
    }

    #[test]
    fn a_code_from_before_with_a_name_still_works() {
        let mut old = code();
        old.addresses.insert(0, "desktop.local:7411".into());
        assert_eq!(Code::parse(&old.to_string()), Some(old));
    }

    #[test]
    fn a_damaged_code_is_noticed() {
        let text = code().to_string();
        let last = if text.ends_with('2') { '3' } else { '2' };
        let typo = format!("{}{last}", &text[..text.len() - 1]);
        for bad in [
            "",
            "hello",
            "yappr://",
            "yappr://x/abc",
            "yappr://desktop:7411/",
            "https://a:1/b",
            &typo,
            &text[..text.len() - 4],
        ] {
            assert_eq!(Code::parse(bad), None, "{bad}");
        }
    }
}
