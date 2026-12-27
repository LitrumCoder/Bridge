//! What a device shows when it opens its pairing window, and the QR payload format:
//! `bridge://pair?fp=<device id>&addr=<ip1:port,ip2:port>&s=<secret>` (base32, ADR-0004).

use std::net::SocketAddr;
use std::time::Duration;

use bridge_core::PairingSecret;
use bridge_discovery::sort_and_filter_peer_addrs;
use bridge_protocol::{DeviceId, base32_decode, base32_encode};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingInvite {
    pub code: String,
    pub qr_uri: String,
    pub expires_in: Duration,
}

impl PairingInvite {
    pub(crate) fn new(
        id: DeviceId,
        addrs: &[SocketAddr],
        code: &PairingSecret,
        qr: &PairingSecret,
        expires_in: Duration,
    ) -> Self {
        let secret = qr.qr_bytes().map(|b| base32_encode(&b)).unwrap_or_default();
        let ordered = sort_and_filter_peer_addrs(addrs.iter().copied());
        let addr_list = if ordered.is_empty() {
            addrs
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        } else {
            ordered
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        Self {
            code: code.code().unwrap_or_default().to_owned(),
            qr_uri: format!(
                "bridge://pair?fp={}&addr={addr_list}&s={secret}",
                id.to_base32()
            ),
            expires_in,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrPayload {
    pub device: DeviceId,
    pub addrs: Vec<SocketAddr>,
    pub secret: PairingSecret,
}

/// Parses a scanned or pasted pairing URI; `None` for anything malformed.
/// Preserves backwards compatibility with both single (`addr=ip:port`) and multi-address
/// (`addr=ip1:port,ip2:port` or repeated `&addr=`) URIs.
pub fn parse_pairing_uri(uri: &str) -> Option<QrPayload> {
    let query = uri.trim().strip_prefix("bridge://pair?")?;
    let (mut device, mut secret, mut addrs) = (None, None, Vec::new());
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        match k {
            "fp" => device = DeviceId::from_base32(v),
            "addr" => {
                for a in v.split(',').filter(|a| !a.is_empty()) {
                    addrs.push(a.parse().ok()?);
                }
            }
            "s" => {
                let bytes: [u8; 16] = base32_decode(v)?.try_into().ok()?;
                secret = Some(PairingSecret::from_qr(bytes));
            }
            _ => {}
        }
    }
    let ordered = sort_and_filter_peer_addrs(addrs.iter().copied());
    let final_addrs = if ordered.is_empty() { addrs } else { ordered };
    Some(QrPayload {
        device: device?,
        addrs: final_addrs,
        secret: secret?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_uri_roundtrips_single_and_multi_addr() {
        let id = DeviceId([9; 32]);
        let addr1: SocketAddr = "192.168.1.20:47800".parse().expect("addr1");
        let addr2: SocketAddr = "10.0.0.15:47800".parse().expect("addr2");
        let code = PairingSecret::from_code("482913").expect("code");
        let qr = PairingSecret::from_qr([0xAB; 16]);

        let single = PairingInvite::new(id, &[addr1], &code, &qr, Duration::from_secs(120));
        assert_eq!(single.code, "482913");
        let parsed_single = parse_pairing_uri(&single.qr_uri).expect("parse single");
        assert_eq!(parsed_single.device, id);
        assert_eq!(parsed_single.addrs, vec![addr1]);
        assert_eq!(parsed_single.secret, qr);

        let multi = PairingInvite::new(id, &[addr2, addr1], &code, &qr, Duration::from_secs(120));
        assert!(
            multi
                .qr_uri
                .contains("addr=192.168.1.20:47800,10.0.0.15:47800")
        );
        let parsed_multi = parse_pairing_uri(&multi.qr_uri).expect("parse multi");
        assert_eq!(parsed_multi.device, id);
        assert_eq!(parsed_multi.addrs, vec![addr1, addr2]);
        assert_eq!(parsed_multi.secret, qr);
    }

    #[test]
    fn malformed_uris_are_rejected() {
        for bad in [
            "",
            "https://example.com",
            "bridge://pair?fp=abc&s=abc",
            "bridge://pair?addr=1.2.3.4:5",
            "bridge://pair?fp=aaaa&addr=nonsense&s=aaaa",
            "bridge://pair?novalue",
        ] {
            assert!(parse_pairing_uri(bad).is_none(), "{bad}");
        }
    }
}
