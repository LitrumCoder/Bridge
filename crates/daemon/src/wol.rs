//! Wake-on-LAN (WoL) magic packet builder and UDP broadcast sender.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};

pub const WOL_PORT: u16 = 9;
pub const MAGIC_PACKET_LEN: usize = 102;

/// Parses a MAC address string (`aa:bb:cc:dd:ee:ff` or `aa-bb-cc-dd-ee-ff`),
/// rejecting all-zero and broadcast addresses.
pub fn parse_mac(s: &str) -> Option<[u8; 6]> {
    bridge_platform::device_control::parse_mac_str(s)
}

/// Builds a standard 102-byte Wake-on-LAN magic packet (`6x 0xFF` followed by `16x MAC`).
pub fn build_magic_packet(mac: [u8; 6]) -> [u8; MAGIC_PACKET_LEN] {
    let mut packet = [0u8; MAGIC_PACKET_LEN];
    packet[..6].fill(0xFF);
    for i in 0..16 {
        let start = 6 + i * 6;
        packet[start..start + 6].copy_from_slice(&mac);
    }
    packet
}

/// Computes the IPv4 directed broadcast address for `subnet / prefix_len`.
pub fn directed_broadcast(subnet: Ipv4Addr, prefix_len: u8) -> Option<Ipv4Addr> {
    if prefix_len == 0 || prefix_len >= 32 {
        return None;
    }
    let mask = !0u32 << (32 - prefix_len);
    let bcast = (u32::from(subnet) & mask) | !mask;
    Some(Ipv4Addr::from(bcast))
}

/// Computes deduplicated broadcast targets: global `255.255.255.255:9`, local subnet
/// directed broadcast (when detectable), and `/24` directed broadcasts for known peer IPv4 LAN addresses.
pub fn broadcast_targets(peer_addrs: &[SocketAddr]) -> Vec<SocketAddr> {
    let mut targets = vec![SocketAddr::V4(SocketAddrV4::new(
        Ipv4Addr::BROADCAST,
        WOL_PORT,
    ))];
    if let Some(net) = bridge_platform::network::current_network()
        && let Some(bcast) = directed_broadcast(net.subnet, net.prefix_len)
    {
        let addr = SocketAddr::V4(SocketAddrV4::new(bcast, WOL_PORT));
        if !targets.contains(&addr) {
            targets.push(addr);
        }
    }
    for sock in peer_addrs {
        if let IpAddr::V4(v4) = sock.ip()
            && !v4.is_loopback()
            && !v4.is_unspecified()
            && let Some(bcast) = directed_broadcast(v4, 24)
        {
            let addr = SocketAddr::V4(SocketAddrV4::new(bcast, WOL_PORT));
            if !targets.contains(&addr) {
                targets.push(addr);
            }
        }
    }
    targets
}

/// Sends a Wake-on-LAN magic packet for `mac` to each UDP target in `targets`.
/// Returns how many packets were successfully sent.
pub fn send_magic_packet_to(mac: [u8; 6], targets: &[SocketAddr]) -> std::io::Result<usize> {
    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    let packet = build_magic_packet(mac);
    let mut sent = 0usize;
    let mut last_err = None;
    for target in targets {
        match socket.send_to(&packet, target) {
            Ok(n) if n == MAGIC_PACKET_LEN => sent += 1,
            Ok(_) => {}
            Err(e) => last_err = Some(e),
        }
    }
    if sent == 0
        && let Some(err) = last_err
    {
        return Err(err);
    }
    Ok(sent)
}

/// Sends Wake-on-LAN packets for all valid MAC addresses of a peer.
pub fn wake_peer(mac_addrs: &[String], peer_addrs: &[SocketAddr]) -> Result<usize, String> {
    let macs: Vec<[u8; 6]> = mac_addrs.iter().filter_map(|s| parse_mac(s)).collect();
    if macs.is_empty() {
        return Err("no valid MAC address saved for this device".into());
    }
    let targets = broadcast_targets(peer_addrs);
    let mut total = 0usize;
    let mut last_err = None;
    for mac in macs {
        match send_magic_packet_to(mac, &targets) {
            Ok(n) => total += n,
            Err(e) => last_err = Some(e),
        }
    }
    if total == 0 {
        return Err(last_err
            .map(|e| format!("failed to send Wake-on-LAN packet: {e}"))
            .unwrap_or_else(|| "failed to send Wake-on-LAN packet".into()));
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn magic_packet_layout_is_exact() {
        let mac = [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x01];
        let pkt = build_magic_packet(mac);
        assert_eq!(pkt.len(), 102);
        assert_eq!(&pkt[..6], &[0xFF; 6]);
        for i in 0..16 {
            assert_eq!(&pkt[6 + i * 6..6 + (i + 1) * 6], &mac);
        }
    }

    #[test]
    fn parses_macs_and_computes_directed_broadcast() {
        assert_eq!(
            parse_mac("AA:BB:CC:DD:EE:01"),
            Some([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x01])
        );
        assert_eq!(
            parse_mac("11-22-33-44-55-66"),
            Some([0x11, 0x22, 0x33, 0x44, 0x55, 0x66])
        );
        assert_eq!(parse_mac("00:00:00:00:00:00"), None);
        assert_eq!(parse_mac("ff:ff:ff:ff:ff:ff"), None);
        assert_eq!(parse_mac("invalid"), None);

        assert_eq!(
            directed_broadcast(Ipv4Addr::new(192, 168, 1, 0), 24),
            Some(Ipv4Addr::new(192, 168, 1, 255))
        );
        assert_eq!(
            directed_broadcast(Ipv4Addr::new(10, 20, 0, 5), 16),
            Some(Ipv4Addr::new(10, 20, 255, 255))
        );
        assert_eq!(directed_broadcast(Ipv4Addr::new(10, 0, 0, 1), 32), None);
        assert_eq!(directed_broadcast(Ipv4Addr::new(10, 0, 0, 1), 0), None);

        let targets = broadcast_targets(&["192.168.50.12:47800".parse().expect("addr")]);
        assert!(targets.contains(&"255.255.255.255:9".parse().expect("bcast")));
        assert!(targets.contains(&"192.168.50.255:9".parse().expect("directed")));
    }

    #[test]
    fn sends_magic_packet_over_loopback_udp() {
        let receiver = UdpSocket::bind("127.0.0.1:0").expect("bind receiver");
        receiver
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");
        let addr = receiver.local_addr().expect("local addr");
        let mac = [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc];

        let sent = send_magic_packet_to(mac, &[addr]).expect("send");
        assert_eq!(sent, 1);

        let mut buf = [0u8; 256];
        let (n, _) = receiver.recv_from(&mut buf).expect("recv");
        assert_eq!(n, MAGIC_PACKET_LEN);
        assert_eq!(&buf[..n], &build_magic_packet(mac));
    }

    #[test]
    fn wake_peer_rejects_empty_or_invalid_macs() {
        assert!(wake_peer(&[], &[]).is_err());
        assert!(wake_peer(&["00:00:00:00:00:00".into()], &[]).is_err());
    }
}
