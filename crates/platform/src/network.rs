//! The network this device is on (ADR-0016): the default gateway's MAC address and the
//! subnet, read without location permissions. The daemon hashes it into a profile
//! fingerprint; mesh routers that change the gateway MAC give several fingerprints.

// The /proc and BSD sysctl parsers are compiled and tested on every OS.
#![allow(dead_code)]

use std::net::Ipv4Addr;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NetworkInfo {
    pub gateway: Ipv4Addr,
    /// From the neighbour table; `None` until the gateway answered ARP.
    pub gateway_mac: Option<[u8; 6]>,
    pub subnet: Ipv4Addr,
    pub prefix_len: u8,
}

impl NetworkInfo {
    /// What identifies the network: the gateway MAC (or its address without one) and
    /// the subnet.
    pub fn identity_bytes(&self) -> Vec<u8> {
        let mut v = match self.gateway_mac {
            Some(m) => m.to_vec(),
            None => self.gateway.octets().to_vec(),
        };
        v.extend_from_slice(&self.subnet.octets());
        v.push(self.prefix_len);
        v
    }
}

fn prefix_of(mask: Ipv4Addr) -> u8 {
    u32::from(mask).leading_ones() as u8
}

/// Parses `/proc/net/route`: the default route's interface and gateway, and the
/// on-link route of that interface for the subnet. Addresses are little-endian hex.
pub(crate) fn parse_proc_route(text: &str) -> Option<(String, Ipv4Addr, Ipv4Addr, u8)> {
    let hex = |s: &str| {
        u32::from_str_radix(s, 16)
            .ok()
            .map(|v| Ipv4Addr::from(v.swap_bytes()))
    };
    let rows: Vec<Vec<&str>> = text
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().collect())
        .collect();
    let mut best: Option<(&str, Ipv4Addr, u32)> = None;
    for r in &rows {
        if r.len() < 8 {
            continue;
        }
        let flags = u32::from_str_radix(r[3], 16).unwrap_or(0);
        let metric: u32 = r[6].parse().unwrap_or(u32::MAX);
        if r[1] == "00000000"
            && r[7] == "00000000"
            && flags & 0x3 == 0x3
            && best.is_none_or(|b| metric < b.2)
        {
            best = Some((r[0], hex(r[2])?, metric));
        }
    }
    let (iface, gw, _) = best?;
    let (subnet, mask) = rows
        .iter()
        .filter(|r| r.len() >= 8 && r[0] == iface && r[2] == "00000000" && r[7] != "00000000")
        .filter_map(|r| Some((hex(r[1])?, hex(r[7])?)))
        .max_by_key(|(_, m)| u32::from(*m))?;
    Some((iface.to_owned(), gw, subnet, prefix_of(mask)))
}

/// Parses `/proc/net/arp` for the MAC of `ip`.
pub(crate) fn parse_proc_arp(text: &str, ip: Ipv4Addr) -> Option<[u8; 6]> {
    let ip = ip.to_string();
    let line = text
        .lines()
        .skip(1)
        .find(|l| l.split_whitespace().next() == Some(ip.as_str()))?;
    let mac = line.split_whitespace().nth(3)?;
    parse_mac(mac)
}

fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let parts: Vec<u8> = s
        .split(':')
        .filter_map(|p| u8::from_str_radix(p, 16).ok())
        .collect();
    let mac: [u8; 6] = parts.try_into().ok()?;
    (mac != [0; 6]).then_some(mac)
}

pub(crate) const BSD_RT_MSGHDR_LEN: usize = 92;

const BSD_RTA_DST: i32 = 0x1;
const BSD_RTA_GATEWAY: i32 = 0x2;
const BSD_RTA_NETMASK: i32 = 0x4;
const BSD_RTF_UP: i32 = 0x1;
const BSD_RTF_GATEWAY: i32 = 0x2;
const BSD_RTF_IFSCOPE: i32 = 0x0100_0000;
const BSD_RTF_DEAD: i32 = 0x2000_0000;
const BSD_AF_INET: u8 = 2;
const BSD_AF_LINK: u8 = 18;

fn bsd_sa_step(sa: &[u8]) -> usize {
    let raw = sa.first().copied().unwrap_or(0) as usize;
    if raw == 0 { 4 } else { (raw + 3) & !3 }
}

fn bsd_sockaddr_ipv4(sa: &[u8]) -> Option<Ipv4Addr> {
    if sa.len() < 8 || sa[1] != BSD_AF_INET {
        return None;
    }
    Some(Ipv4Addr::new(sa[4], sa[5], sa[6], sa[7]))
}

/// Decodes a possibly truncated BSD `RTA_NETMASK` sockaddr into an IPv4 mask.
fn bsd_sockaddr_netmask(sa: &[u8]) -> Option<Ipv4Addr> {
    let Some(&raw_len) = sa.first() else {
        return Some(Ipv4Addr::UNSPECIFIED);
    };
    let sa_len = raw_len as usize;
    if sa_len == 0 {
        return Some(Ipv4Addr::UNSPECIFIED);
    }
    if sa.len() < 4 || (sa[1] != 0 && sa[1] != BSD_AF_INET) {
        return None;
    }
    let mut octets = [0u8; 4];
    let copy_len = sa_len.min(8).min(sa.len()).saturating_sub(4);
    octets[..copy_len].copy_from_slice(&sa[4..4 + copy_len]);
    Some(Ipv4Addr::from(octets))
}

pub(crate) fn bsd_sockaddr_mac(sa: &[u8]) -> Option<[u8; 6]> {
    if sa.len() < 8 || sa[1] != BSD_AF_LINK {
        return None;
    }
    let nlen = sa[5] as usize;
    let alen = sa[6] as usize;
    if alen != 6 {
        return None;
    }
    let start = 8 + nlen;
    let bytes = sa.get(start..start + 6)?;
    if bytes == [0; 6] {
        return None;
    }
    let mut mac = [0u8; 6];
    mac.copy_from_slice(bytes);
    Some(mac)
}

fn bsd_iter_routes(buf: &[u8], hdr_len: usize) -> Vec<(u16, i32, i32, &[u8])> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + hdr_len <= buf.len() {
        let msg = &buf[off..];
        let msglen = u16::from_le_bytes([msg[0], msg[1]]) as usize;
        if msglen < hdr_len || off + msglen > buf.len() {
            break;
        }
        let index = u16::from_le_bytes([msg[4], msg[5]]);
        let flags = i32::from_le_bytes([msg[8], msg[9], msg[10], msg[11]]);
        let addrs = i32::from_le_bytes([msg[12], msg[13], msg[14], msg[15]]);
        out.push((index, flags, addrs, &msg[hdr_len..msglen]));
        off += msglen;
    }
    out
}

fn bsd_extract_addrs(addrs_mask: i32, mut payload: &[u8]) -> [Option<&[u8]>; 3] {
    let mut found: [Option<&[u8]>; 3] = [None, None, None];
    for (bit, slot) in found.iter_mut().enumerate() {
        if addrs_mask & (1 << bit) == 0 {
            continue;
        }
        if payload.is_empty() {
            break;
        }
        let step = bsd_sa_step(payload);
        let sa_len = (payload[0] as usize).min(payload.len());
        *slot = Some(&payload[..sa_len]);
        payload = payload.get(step..).unwrap_or(&[]);
    }
    found
}

/// Extracts `(rtm_index, gateway)` for the active IPv4 default route in a BSD `NET_RT_DUMP` buffer.
pub(crate) fn parse_bsd_default_route(buf: &[u8], hdr_len: usize) -> Option<(u16, Ipv4Addr)> {
    let mut scoped_fallback = None;
    for (index, flags, addrs, payload) in bsd_iter_routes(buf, hdr_len) {
        if flags & BSD_RTF_UP == 0 || flags & BSD_RTF_GATEWAY == 0 || flags & BSD_RTF_DEAD != 0 {
            continue;
        }
        if addrs & (BSD_RTA_DST | BSD_RTA_GATEWAY) != (BSD_RTA_DST | BSD_RTA_GATEWAY) {
            continue;
        }
        let [dst_sa, gw_sa, mask_sa] = bsd_extract_addrs(addrs, payload);
        if dst_sa.and_then(bsd_sockaddr_ipv4) != Some(Ipv4Addr::UNSPECIFIED) {
            continue;
        }
        if let Some(m) = mask_sa
            && bsd_sockaddr_netmask(m) != Some(Ipv4Addr::UNSPECIFIED)
        {
            continue;
        }
        let Some(gw) = gw_sa.and_then(bsd_sockaddr_ipv4) else {
            continue;
        };
        if gw.is_unspecified() {
            continue;
        }
        if flags & BSD_RTF_IFSCOPE == 0 {
            return Some((index, gw));
        }
        if scoped_fallback.is_none() {
            scoped_fallback = Some((index, gw));
        }
    }
    scoped_fallback
}

/// Extracts the gateway's 6-byte MAC address from a BSD `NET_RT_FLAGS` (`RTF_LLINFO`) ARP dump.
pub(crate) fn parse_bsd_arp(buf: &[u8], gateway: Ipv4Addr, hdr_len: usize) -> Option<[u8; 6]> {
    for (_index, flags, addrs, payload) in bsd_iter_routes(buf, hdr_len) {
        if flags & BSD_RTF_DEAD != 0 {
            continue;
        }
        let [dst_sa, gw_sa, _] = bsd_extract_addrs(addrs, payload);
        if dst_sa.and_then(bsd_sockaddr_ipv4) == Some(gateway)
            && let Some(mac) = gw_sa.and_then(bsd_sockaddr_mac)
        {
            return Some(mac);
        }
    }
    None
}

/// Finds the on-link `(subnet, prefix_len)` matching `gateway` on `if_index` in a BSD `NET_RT_DUMP`.
pub(crate) fn parse_bsd_onlink_subnet(
    buf: &[u8],
    if_index: u16,
    gateway: Ipv4Addr,
    hdr_len: usize,
) -> Option<(Ipv4Addr, u8)> {
    let gw_u32 = u32::from(gateway);
    let mut best: Option<(Ipv4Addr, u8)> = None;
    for (index, flags, addrs, payload) in bsd_iter_routes(buf, hdr_len) {
        if index != if_index
            || flags & BSD_RTF_UP == 0
            || flags & BSD_RTF_GATEWAY != 0
            || flags & BSD_RTF_DEAD != 0
        {
            continue;
        }
        if addrs & (BSD_RTA_DST | BSD_RTA_NETMASK) != (BSD_RTA_DST | BSD_RTA_NETMASK) {
            continue;
        }
        let [dst_sa, _, mask_sa] = bsd_extract_addrs(addrs, payload);
        let Some(dst) = dst_sa.and_then(bsd_sockaddr_ipv4) else {
            continue;
        };
        let Some(mask) = mask_sa.and_then(bsd_sockaddr_netmask) else {
            continue;
        };
        let prefix = prefix_of(mask);
        if prefix == 0 || prefix == 32 {
            continue;
        }
        let mask_u32 = u32::from(mask);
        if (gw_u32 & mask_u32) == (u32::from(dst) & mask_u32)
            && best.is_none_or(|(_, p)| prefix > p)
        {
            best = Some((Ipv4Addr::from(u32::from(dst) & mask_u32), prefix));
        }
    }
    best
}

/// The current network, or `None` without a default route.
pub fn current_network() -> Option<NetworkInfo> {
    #[cfg(target_os = "linux")]
    {
        let route = std::fs::read_to_string("/proc/net/route").ok()?;
        let (_, gateway, subnet, prefix_len) = parse_proc_route(&route)?;
        let arp = std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
        Some(NetworkInfo {
            gateway,
            gateway_mac: parse_proc_arp(&arp, gateway),
            subnet,
            prefix_len,
        })
    }
    #[cfg(windows)]
    {
        crate::windows::current_network()
    }
    #[cfg(target_os = "macos")]
    {
        crate::macos::current_network()
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

/// Looks up the neighbour-table (ARP) MAC address for an IPv4 peer, if known.
pub fn peer_mac_for_ip(ip: Ipv4Addr) -> Option<[u8; 6]> {
    #[cfg(target_os = "linux")]
    {
        let arp = std::fs::read_to_string("/proc/net/arp").ok()?;
        parse_proc_arp(&arp, ip)
    }
    #[cfg(windows)]
    {
        crate::windows::peer_mac_for_ip(ip)
    }
    #[cfg(target_os = "macos")]
    {
        crate::macos::peer_mac_for_ip(ip)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = ip;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTE: &str =
        "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT
eth0\t00000000\t0150A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0
eth0\t0050A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0
wlan0\t00000000\t01AFA8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0
wlan0\t00AFA8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0
";

    const ARP: &str =
        "IP address       HW type     Flags       HW address            Mask     Device
192.168.80.1     0x1         0x2         a4:2b:b0:11:22:33     *        eth0
192.168.175.1    0x1         0x0         00:00:00:00:00:00     *        wlan0
";

    #[test]
    fn linux_tables_give_the_gateway_and_subnet() {
        let (iface, gw, subnet, prefix) = parse_proc_route(ROUTE).unwrap();
        assert_eq!(iface, "eth0", "lowest metric wins");
        assert_eq!(gw, Ipv4Addr::new(192, 168, 80, 1));
        assert_eq!(subnet, Ipv4Addr::new(192, 168, 80, 0));
        assert_eq!(prefix, 24);
        assert_eq!(
            parse_proc_arp(ARP, gw),
            Some([0xa4, 0x2b, 0xb0, 0x11, 0x22, 0x33])
        );
        assert_eq!(
            parse_proc_arp(ARP, Ipv4Addr::new(192, 168, 175, 1)),
            None,
            "incomplete entry"
        );
        assert_eq!(parse_proc_route("Iface\tDestination\n"), None);
    }

    #[test]
    fn identity_prefers_the_gateway_mac() {
        let mut n = NetworkInfo {
            gateway: Ipv4Addr::new(10, 0, 0, 1),
            gateway_mac: Some([1, 2, 3, 4, 5, 6]),
            subnet: Ipv4Addr::new(10, 0, 0, 0),
            prefix_len: 24,
        };
        assert_eq!(n.identity_bytes(), vec![1, 2, 3, 4, 5, 6, 10, 0, 0, 0, 24]);
        n.gateway_mac = None;
        assert_eq!(n.identity_bytes()[..4], [10, 0, 0, 1]);
        assert_eq!(prefix_of(Ipv4Addr::new(255, 255, 240, 0)), 20);
    }

    #[test]
    fn this_machine_has_a_network_or_none() {
        // Only checks that reading the OS tables never panics.
        let _ = current_network();
    }

    fn bsd_push_msg(buf: &mut Vec<u8>, index: u16, flags: i32, addrs: i32, sas: &[&[u8]]) {
        let mut msg = vec![0u8; BSD_RT_MSGHDR_LEN];
        for sa in sas {
            msg.extend_from_slice(sa);
            while !(msg.len() - BSD_RT_MSGHDR_LEN).is_multiple_of(4) {
                msg.push(0);
            }
        }
        let len = (msg.len() as u16).to_le_bytes();
        msg[0..2].copy_from_slice(&len);
        msg[4..6].copy_from_slice(&index.to_le_bytes());
        msg[8..12].copy_from_slice(&flags.to_le_bytes());
        msg[12..16].copy_from_slice(&addrs.to_le_bytes());
        buf.extend_from_slice(&msg);
    }

    fn bsd_sa_in(ip: Ipv4Addr) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0] = 16;
        b[1] = BSD_AF_INET;
        b[4..8].copy_from_slice(&ip.octets());
        b
    }

    fn bsd_sa_dl(iface: &str, mac: [u8; 6]) -> Vec<u8> {
        let nlen = iface.len() as u8;
        let total = 8 + iface.len() + 6;
        let mut b = vec![0u8; total];
        b[0] = total as u8;
        b[1] = BSD_AF_LINK;
        b[5] = nlen;
        b[6] = 6;
        b[8..8 + iface.len()].copy_from_slice(iface.as_bytes());
        b[8 + iface.len()..].copy_from_slice(&mac);
        b
    }

    #[test]
    fn bsd_sysctl_buffers_give_gateway_subnet_and_mac() {
        let mut dump = Vec::new();
        // Scoped fallback on en1, then global default route on en0, plus /24 on-link route.
        bsd_push_msg(
            &mut dump,
            5,
            BSD_RTF_UP | BSD_RTF_GATEWAY | BSD_RTF_IFSCOPE,
            BSD_RTA_DST | BSD_RTA_GATEWAY | BSD_RTA_NETMASK,
            &[
                &bsd_sa_in(Ipv4Addr::UNSPECIFIED),
                &bsd_sa_in(Ipv4Addr::new(10, 0, 0, 1)),
                &[0u8; 4],
            ],
        );
        bsd_push_msg(
            &mut dump,
            4,
            BSD_RTF_UP | BSD_RTF_GATEWAY,
            BSD_RTA_DST | BSD_RTA_GATEWAY | BSD_RTA_NETMASK,
            &[
                &bsd_sa_in(Ipv4Addr::UNSPECIFIED),
                &bsd_sa_in(Ipv4Addr::new(192, 168, 80, 1)),
                &[0u8; 4],
            ],
        );
        // Compressed /24 BSD netmask: sa_len = 7 -> [255, 255, 255].
        bsd_push_msg(
            &mut dump,
            4,
            BSD_RTF_UP,
            BSD_RTA_DST | BSD_RTA_NETMASK,
            &[
                &bsd_sa_in(Ipv4Addr::new(192, 168, 80, 0)),
                &[7, 0, 0, 0, 255, 255, 255],
            ],
        );

        let (idx, gw) = parse_bsd_default_route(&dump, BSD_RT_MSGHDR_LEN).unwrap();
        assert_eq!(idx, 4);
        assert_eq!(gw, Ipv4Addr::new(192, 168, 80, 1));
        assert_eq!(
            parse_bsd_onlink_subnet(&dump, idx, gw, BSD_RT_MSGHDR_LEN),
            Some((Ipv4Addr::new(192, 168, 80, 0), 24))
        );

        let mut arp = Vec::new();
        bsd_push_msg(
            &mut arp,
            4,
            BSD_RTF_UP,
            BSD_RTA_DST | BSD_RTA_GATEWAY,
            &[
                &bsd_sa_in(gw),
                &bsd_sa_dl("en0", [0xa4, 0x2b, 0xb0, 0x11, 0x22, 0x33]),
            ],
        );
        assert_eq!(
            parse_bsd_arp(&arp, gw, BSD_RT_MSGHDR_LEN),
            Some([0xa4, 0x2b, 0xb0, 0x11, 0x22, 0x33])
        );
        assert_eq!(
            parse_bsd_arp(&arp, Ipv4Addr::new(10, 0, 0, 1), BSD_RT_MSGHDR_LEN),
            None
        );
    }
}
