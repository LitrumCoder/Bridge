//! Smart network interface classification and VPN-safe LAN address selection.
//!
//! Filters and deprioritizes VPN tunnels (TUN/TAP, xray, happ-xray, sing-box, wintun,
//! WireGuard, Tailscale, utun), virtual bridges (WSL/vEthernet, Docker, libvirt, VMware),
//! APIPA (`169.254.0.0/16`), unscoped IPv6 link-local (`fe80::` with `scope_id == 0`),
//! and loopback so real physical LAN IPv4 addresses are always advertised and dialed first.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InterfaceKind {
    PhysicalLan,
    Vpn,
    Virtual,
    LinkLocal,
    Loopback,
}

impl InterfaceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PhysicalLan => "physical_lan",
            Self::Vpn => "vpn",
            Self::Virtual => "virtual",
            Self::LinkLocal => "link_local",
            Self::Loopback => "loopback",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LocalInterface {
    pub name: String,
    pub ip: IpAddr,
    pub netmask: Option<IpAddr>,
    pub prefix_len: Option<u8>,
    pub broadcast_v4: Option<Ipv4Addr>,
    pub index: Option<u32>,
    pub is_up: bool,
    pub is_p2p: bool,
    pub kind: InterfaceKind,
}

const VPN_SUBSTRINGS: &[&str] = &[
    "happ-xray",
    "xray",
    "sing-box",
    "singbox",
    "wintun",
    "wireguard",
    "tailscale",
    "zerotier",
    "openvpn",
    "nordlynx",
    "mullvad",
    "proton",
    "amnezia",
    "clash",
    "mihomo",
    "v2ray",
    "nekoray",
    "nekobox",
    "hiddify",
    "tun2socks",
    "cscotun",
    "anyconnect",
    "fortinet",
    "globalprotect",
    "softether",
    "radmin",
    "cloudflare",
    "warp",
    "vpn",
];

const VPN_PREFIXES: &[&str] = &["utun", "tun", "tap", "wg", "ppp", "ipsec", "gif", "stf"];

const VIRTUAL_SUBSTRINGS: &[&str] = &[
    "vethernet",
    "wsl",
    "hyper-v",
    "docker",
    "podman",
    "virbr",
    "vmnet",
    "vboxnet",
    "virtualbox",
    "vmware",
    "qemu",
    "flannel",
    "calico",
    "hamachi",
    "npcap",
    "teredo",
    "isatap",
    "6to4",
    "virtual",
    "local area connection*",
    "подключение по локальной сети*",
];

const VIRTUAL_PREFIXES: &[&str] = &[
    "br-", "virbr", "veth", "cni", "kube", "lxc", "lxd", "incus", "anpi", "awdl", "llw", "feth",
];

fn matches_prefix_token(lower: &str, prefix: &str) -> bool {
    if !lower.starts_with(prefix) {
        return false;
    }
    let rest = &lower[prefix.len()..];
    rest.is_empty()
        || prefix.ends_with('-')
        || rest.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '_' | ' ' | '.'))
}

pub fn is_ipv4_cgnat(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 100 && (64..=127).contains(&b)
}

/// RFC 2544 benchmark range (`198.18.0.0/15`), widely used by sing-box/clash/xray fake-IP TUN.
pub fn is_ipv4_fake_ip(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 198 && (b == 18 || b == 19)
}

pub fn is_ipv6_link_local(ip: Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xffc0) == 0xfe80
}

pub fn is_ipv6_ula(ip: Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xfe00) == 0xfc00
}

pub fn is_unscoped_ipv6_link_local(addr: SocketAddr) -> bool {
    matches!(addr, SocketAddr::V6(v6) if is_ipv6_link_local(*v6.ip()) && v6.scope_id() == 0)
}

/// Classifies a local OS network interface by name, IP address, and point-to-point flag.
pub fn classify_interface(name: &str, ip: IpAddr, is_p2p: bool) -> InterfaceKind {
    let lower = name.trim().to_ascii_lowercase();

    if ip.is_loopback()
        || lower == "lo"
        || lower == "lo0"
        || lower.starts_with("loopback")
        || lower.contains("loopback")
    {
        return InterfaceKind::Loopback;
    }

    match ip {
        IpAddr::V4(v4) if v4.is_link_local() => return InterfaceKind::LinkLocal,
        IpAddr::V6(v6) if is_ipv6_link_local(v6) => return InterfaceKind::LinkLocal,
        _ => {}
    }

    if VPN_SUBSTRINGS.iter().any(|pat| lower.contains(pat))
        || VPN_PREFIXES
            .iter()
            .any(|pre| matches_prefix_token(&lower, pre))
    {
        return InterfaceKind::Vpn;
    }

    if VIRTUAL_SUBSTRINGS.iter().any(|pat| lower.contains(pat))
        || VIRTUAL_PREFIXES
            .iter()
            .any(|pre| matches_prefix_token(&lower, pre))
    {
        return InterfaceKind::Virtual;
    }

    if is_p2p {
        return InterfaceKind::Vpn;
    }

    if let IpAddr::V4(v4) = ip
        && (is_ipv4_fake_ip(v4) || is_ipv4_cgnat(v4))
    {
        return InterfaceKind::Vpn;
    }

    InterfaceKind::PhysicalLan
}

/// Lower score = higher priority when dialing or selecting a LAN IPv4 address.
pub fn ipv4_lan_priority(ip: Ipv4Addr) -> u8 {
    if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
        return 15;
    }
    if ip.is_loopback() {
        return 12;
    }
    if ip.is_link_local() {
        return 10;
    }
    if is_ipv4_fake_ip(ip) {
        return 9;
    }
    let [a, b, _, _] = ip.octets();
    if a == 192 && b == 168 {
        return 0;
    }
    if a == 10 {
        return 1;
    }
    if a == 172 && (16..=31).contains(&b) {
        // Slightly below 192.168/10 because Docker/WSL/xray TUN commonly use 172.17-31.x.x.
        return 2;
    }
    if is_ipv4_cgnat(ip) {
        return 5;
    }
    3
}

/// Lower score = higher priority when sorting peer addresses.
pub fn addr_priority(addr: SocketAddr) -> u8 {
    match addr {
        SocketAddr::V4(v4) => ipv4_lan_priority(*v4.ip()),
        SocketAddr::V6(v6) => {
            let ip = *v6.ip();
            if ip.is_unspecified() || ip.is_multicast() {
                15
            } else if ip.is_loopback() {
                13
            } else if is_ipv6_link_local(ip) {
                if v6.scope_id() != 0 { 8 } else { 14 }
            } else if is_ipv6_ula(ip) {
                6
            } else {
                7
            }
        }
    }
}

/// Filters unusable addresses (unspecified, multicast, unscoped `fe80::`), deduplicates,
/// and sorts so physical LAN IPv4 addresses are always first.
pub fn sort_and_filter_peer_addrs(addrs: impl IntoIterator<Item = SocketAddr>) -> Vec<SocketAddr> {
    let mut seen = HashSet::new();
    let mut out: Vec<SocketAddr> = addrs
        .into_iter()
        .filter(|a| {
            !a.ip().is_unspecified()
                && !a.ip().is_multicast()
                && !is_unscoped_ipv6_link_local(*a)
                && seen.insert(*a)
        })
        .collect();
    out.sort_by_key(|a| addr_priority(*a));
    out
}

fn compute_broadcast_v4(ip: Ipv4Addr, netmask: Ipv4Addr) -> Option<Ipv4Addr> {
    let mask = u32::from(netmask);
    if mask == 0 || mask == u32::MAX {
        return None;
    }
    let bcast = Ipv4Addr::from(u32::from(ip) | !mask);
    (!bcast.is_unspecified() && !bcast.is_loopback()).then_some(bcast)
}

fn netmask_prefix_v4(mask: Ipv4Addr) -> u8 {
    u32::from(mask).leading_ones() as u8
}

fn netmask_prefix_v6(mask: Ipv6Addr) -> u8 {
    u128::from(mask).leading_ones() as u8
}

/// Enumerates all OS network interfaces with VPN/virtual classification.
pub fn enumerate_interfaces() -> Vec<LocalInterface> {
    let Ok(raw) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut out: Vec<LocalInterface> = raw
        .into_iter()
        .map(|iface| {
            let ip = iface.ip();
            let is_up = iface.is_oper_up();
            let is_p2p = iface.is_p2p();
            let (netmask, prefix_len, broadcast_v4) = match &iface.addr {
                if_addrs::IfAddr::V4(v4) => {
                    let bcast = v4
                        .broadcast
                        .filter(|b| !b.is_unspecified() && !b.is_loopback())
                        .or_else(|| compute_broadcast_v4(v4.ip, v4.netmask));
                    (
                        Some(IpAddr::V4(v4.netmask)),
                        Some(netmask_prefix_v4(v4.netmask)),
                        bcast,
                    )
                }
                if_addrs::IfAddr::V6(v6) => (
                    Some(IpAddr::V6(v6.netmask)),
                    Some(netmask_prefix_v6(v6.netmask)),
                    None,
                ),
            };
            let kind = classify_interface(&iface.name, ip, is_p2p);
            LocalInterface {
                name: iface.name,
                ip,
                netmask,
                prefix_len,
                broadcast_v4,
                index: iface.index,
                is_up,
                is_p2p,
                kind,
            }
        })
        .collect();

    out.sort_by(|a, b| {
        let rank = |i: &LocalInterface| -> (u8, u8, u8) {
            let kind_rank = match i.kind {
                InterfaceKind::PhysicalLan => 0,
                InterfaceKind::Virtual => 1,
                InterfaceKind::Vpn => 2,
                InterfaceKind::LinkLocal => 3,
                InterfaceKind::Loopback => 4,
            };
            let up_rank = u8::from(!i.is_up);
            let ip_rank = match i.ip {
                IpAddr::V4(v4) => ipv4_lan_priority(v4),
                IpAddr::V6(_) => 20,
            };
            (up_rank, kind_rank, ip_rank)
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.ip.cmp(&b.ip))
    });
    out
}

/// Selects all usable physical LAN IPv4 addresses from an interface list, in priority order.
pub fn select_lan_ipv4s(ifaces: &[LocalInterface]) -> Vec<Ipv4Addr> {
    let mut candidates: Vec<(u8, Ipv4Addr)> = ifaces
        .iter()
        .filter(|i| i.is_up && i.kind == InterfaceKind::PhysicalLan)
        .filter_map(|i| match i.ip {
            IpAddr::V4(v4)
                if !v4.is_loopback()
                    && !v4.is_link_local()
                    && !v4.is_unspecified()
                    && !v4.is_multicast()
                    && !v4.is_broadcast()
                    && !is_ipv4_cgnat(v4)
                    && !is_ipv4_fake_ip(v4) =>
            {
                Some((ipv4_lan_priority(v4), v4))
            }
            _ => None,
        })
        .collect();
    candidates.sort_by_key(|(prio, ip)| (*prio, *ip));
    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .map(|(_, ip)| ip)
        .filter(|ip| seen.insert(*ip))
        .collect()
}

/// All active physical LAN IPv4 addresses of this machine in priority order.
pub fn local_lan_ipv4s() -> Vec<Ipv4Addr> {
    select_lan_ipv4s(&enumerate_interfaces())
}

/// Computes directed IPv4 broadcast targets for physical LAN interfaces plus `255.255.255.255`.
pub fn broadcast_targets_v4_from(ifaces: &[LocalInterface], port: u16) -> Vec<SocketAddr> {
    let mut seen = HashSet::new();
    let mut targets = Vec::new();
    for iface in ifaces {
        if !iface.is_up || iface.kind != InterfaceKind::PhysicalLan {
            continue;
        }
        if let Some(bcast) = iface.broadcast_v4
            && seen.insert(bcast)
        {
            targets.push(SocketAddr::new(IpAddr::V4(bcast), port));
        }
    }
    if seen.insert(Ipv4Addr::BROADCAST) {
        targets.push(SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), port));
    }
    targets
}

pub fn local_broadcast_targets_v4(port: u16) -> Vec<SocketAddr> {
    broadcast_targets_v4_from(&enumerate_interfaces(), port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddrV6;

    fn mk_iface(
        name: &str,
        ip: &str,
        mask: Option<&str>,
        is_up: bool,
        is_p2p: bool,
    ) -> LocalInterface {
        let ip: IpAddr = ip.parse().expect("ip");
        let netmask = mask.map(|m| m.parse::<IpAddr>().expect("mask"));
        let broadcast_v4 = match (ip, netmask) {
            (IpAddr::V4(v4), Some(IpAddr::V4(m))) => compute_broadcast_v4(v4, m),
            _ => None,
        };
        let kind = classify_interface(name, ip, is_p2p);
        LocalInterface {
            name: name.to_owned(),
            ip,
            netmask,
            prefix_len: match netmask {
                Some(IpAddr::V4(m)) => Some(netmask_prefix_v4(m)),
                Some(IpAddr::V6(m)) => Some(netmask_prefix_v6(m)),
                None => None,
            },
            broadcast_v4,
            index: Some(1),
            is_up,
            is_p2p,
            kind,
        }
    }

    #[test]
    fn vpn_and_virtual_adapters_are_filtered_out_of_lan_ips() {
        let ifaces = vec![
            mk_iface(
                "happ-xray",
                "172.19.0.1",
                Some("255.255.255.252"),
                true,
                true,
            ),
            mk_iface(
                "sing-box",
                "172.19.0.5",
                Some("255.255.255.252"),
                true,
                false,
            ),
            mk_iface("xray0", "198.18.0.1", Some("255.254.0.0"), true, true),
            mk_iface("wintun", "10.9.0.2", Some("255.255.255.0"), true, false),
            mk_iface("wg0", "10.8.0.2", Some("255.255.255.0"), true, true),
            mk_iface(
                "Tailscale",
                "100.64.12.34",
                Some("255.192.0.0"),
                true,
                false,
            ),
            mk_iface(
                "vEthernet (WSL)",
                "172.26.160.1",
                Some("255.255.240.0"),
                true,
                false,
            ),
            mk_iface("docker0", "172.17.0.1", Some("255.255.0.0"), true, false),
            mk_iface(
                "br-abcdef12",
                "172.18.0.1",
                Some("255.255.0.0"),
                true,
                false,
            ),
            mk_iface(
                "virbr0",
                "192.168.122.1",
                Some("255.255.255.0"),
                true,
                false,
            ),
            mk_iface("utun4", "10.200.0.2", Some("255.255.255.0"), true, true),
            mk_iface(
                "Ethernet",
                "169.254.10.20",
                Some("255.255.0.0"),
                true,
                false,
            ),
            mk_iface("lo", "127.0.0.1", Some("255.0.0.0"), true, false),
            mk_iface(
                "Беспроводная сеть",
                "192.168.1.42",
                Some("255.255.255.0"),
                true,
                false,
            ),
            mk_iface(
                "Ethernet 2",
                "10.0.0.15",
                Some("255.255.255.0"),
                true,
                false,
            ),
            mk_iface(
                "Wi-Fi Down",
                "192.168.88.5",
                Some("255.255.255.0"),
                false,
                false,
            ),
        ];

        assert_eq!(ifaces[0].kind, InterfaceKind::Vpn);
        assert_eq!(ifaces[1].kind, InterfaceKind::Vpn);
        assert_eq!(ifaces[2].kind, InterfaceKind::Vpn);
        assert_eq!(ifaces[3].kind, InterfaceKind::Vpn);
        assert_eq!(ifaces[4].kind, InterfaceKind::Vpn);
        assert_eq!(ifaces[5].kind, InterfaceKind::Vpn);
        assert_eq!(ifaces[6].kind, InterfaceKind::Virtual);
        assert_eq!(ifaces[7].kind, InterfaceKind::Virtual);
        assert_eq!(ifaces[8].kind, InterfaceKind::Virtual);
        assert_eq!(ifaces[9].kind, InterfaceKind::Virtual);
        assert_eq!(ifaces[10].kind, InterfaceKind::Vpn);
        assert_eq!(ifaces[11].kind, InterfaceKind::LinkLocal);
        assert_eq!(ifaces[12].kind, InterfaceKind::Loopback);
        assert_eq!(ifaces[13].kind, InterfaceKind::PhysicalLan);
        assert_eq!(ifaces[14].kind, InterfaceKind::PhysicalLan);

        let selected = select_lan_ipv4s(&ifaces);
        assert_eq!(
            selected,
            vec![Ipv4Addr::new(192, 168, 1, 42), Ipv4Addr::new(10, 0, 0, 15),]
        );

        let bcast = broadcast_targets_v4_from(&ifaces, 47801);
        assert_eq!(
            bcast,
            vec![
                "192.168.1.255:47801".parse().expect("bcast1"),
                "10.0.0.255:47801".parse().expect("bcast2"),
                "255.255.255.255:47801".parse().expect("bcast3"),
            ]
        );
    }

    #[test]
    fn sort_and_filter_peer_addrs_puts_lan_ipv4_first_and_drops_unscoped_fe80() {
        let unscoped_fe80 = SocketAddr::V6(SocketAddrV6::new(
            "fe80::1".parse().expect("v6"),
            47800,
            0,
            0,
        ));
        let scoped_fe80 = SocketAddr::V6(SocketAddrV6::new(
            "fe80::2".parse().expect("v6"),
            47800,
            0,
            7,
        ));
        let input: Vec<SocketAddr> = vec![
            unscoped_fe80,
            "127.0.0.1:47800".parse().expect("lo"),
            "169.254.1.2:47800".parse().expect("apipa"),
            "172.19.0.1:47800".parse().expect("vpn"),
            scoped_fe80,
            "100.64.0.5:47800".parse().expect("cgnat"),
            "10.0.0.9:47800".parse().expect("lan10"),
            "192.168.1.20:47800".parse().expect("lan192"),
            "192.168.1.20:47800".parse().expect("dup"),
            "0.0.0.0:47800".parse().expect("unspec"),
        ];
        let sorted = sort_and_filter_peer_addrs(input);
        assert!(
            !sorted.contains(&unscoped_fe80),
            "unscoped fe80 must be filtered"
        );
        assert!(
            sorted.contains(&scoped_fe80),
            "scoped fe80 stays as fallback"
        );
        assert_eq!(
            sorted[0],
            "192.168.1.20:47800".parse::<SocketAddr>().expect("lan")
        );
        assert_eq!(
            sorted[1],
            "10.0.0.9:47800".parse::<SocketAddr>().expect("lan10")
        );
        assert_eq!(
            sorted[2],
            "172.19.0.1:47800".parse::<SocketAddr>().expect("172")
        );
        assert_eq!(
            sorted.iter().filter(|a| **a == sorted[0]).count(),
            1,
            "deduplicated"
        );
    }
}
