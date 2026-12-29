//! The pairing code: where the server is, how to recognise it, and a secret
//! that works once.
//!
//! `yappr://desktop.local:7411/3Fk9-…`. After the slash, in groups of four:
//! the first half of the certificate's fingerprint, the secret, and the
//! server's other addresses.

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
    /// Every address has the same port.
    pub fn new(
        name: &str,
        addresses: &[IpAddr],
        port: u16,
        fingerprint: &[u8; 32],
        secret: [u8; SECRET],
    ) -> Self {
        let hosts = [name.to_owned()]
            .into_iter()
            .chain(addresses.iter().map(IpAddr::to_string));
        let mut short = [0; FINGERPRINT];
        short.copy_from_slice(&fingerprint[..FINGERPRINT]);
        Self {
            addresses: hosts.map(|h| address(&h, port)).collect(),
            fingerprint: short,
            secret,
        }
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
        Code::new(
            "desktop.local",
            &["192.168.1.20".parse().unwrap(), "fd00::1".parse().unwrap()],
            7411,
            &[7; 32],
            [9; SECRET],
        )
    }

    #[test]
    fn a_code_survives_being_copied() {
        let text = code().to_string();
        assert!(text.starts_with("yappr://desktop.local:7411/"), "{text}");
        assert_eq!(Code::parse(&text), Some(code()));
        let mangled = format!("  {}\n {} ", &text[..30], &text[30..]);
        assert_eq!(Code::parse(&mangled), Some(code()));
        assert_eq!(
            code().addresses,
            ["desktop.local:7411", "192.168.1.20:7411", "[fd00::1]:7411"]
        );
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
