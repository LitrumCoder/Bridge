//! Fallback UDP LAN Broadcast Beacon (UDP port `47801`).
//!
//! Works alongside mDNS so devices still discover each other when routers or Windows
//! Firewall block `224.0.0.251:5353` multicast. Supports instant re-announcement and
//! active probing on network interface changes.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bridge_protocol::{DeviceId, PROTOCOL_VERSION};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tracing::debug;

use crate::iface::{local_broadcast_targets_v4, local_lan_ipv4s, sort_and_filter_peer_addrs};
use crate::{
    AdState, Advertisement, Discovered, Discovery, DiscoveryDiagnostics, DiscoveryError,
    DiscoveryEvent, MAX_NAME_LEN,
};

pub const UDP_BEACON_PORT: u16 = 47801;

const BEACON_MAGIC: [u8; 4] = *b"BRDG";
const BEACON_WIRE_VERSION: u8 = 1;
const BEACON_HEADER_LEN: usize = 4 + 1 + 8;
const MAX_BEACON_PACKET: usize = 512;
const TAG_DOMAIN: &[u8] = b"bridge-udp-beacon-v1:";
const MAX_VERSION_LEN: usize = 32;
const MAX_BEACON_ADDRS: usize = 8;
const REPLY_MIN_GAP: Duration = Duration::from_millis(350);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum BeaconKind {
    Announce = 1,
    Withdraw = 2,
    Probe = 3,
}

impl BeaconKind {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Announce),
            2 => Some(Self::Withdraw),
            3 => Some(Self::Probe),
            _ => None,
        }
    }
}

fn state_to_u8(state: AdState) -> u8 {
    match state {
        AdState::Connected => 0,
        AdState::Paused => 1,
        AdState::Left => 2,
    }
}

fn state_from_u8(v: u8) -> AdState {
    match v {
        1 => AdState::Paused,
        2 => AdState::Left,
        _ => AdState::Connected,
    }
}

/// Compact structured metadata carried in each UDP LAN broadcast beacon packet.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BeaconPacket {
    pub kind: u8,
    pub id: [u8; 32],
    pub name: Option<String>,
    pub port: u16,
    pub state: u8,
    pub protocol: u16,
    pub version: String,
    pub addrs: Vec<[u8; 4]>,
}

fn integrity_tag(payload: &[u8]) -> [u8; 8] {
    let mut data = Vec::with_capacity(TAG_DOMAIN.len() + payload.len());
    data.extend_from_slice(TAG_DOMAIN);
    data.extend_from_slice(payload);
    let d = digest(&SHA256, &data);
    let mut tag = [0u8; 8];
    tag.copy_from_slice(&d.as_ref()[..8]);
    tag
}

pub fn encode_beacon(packet: &BeaconPacket) -> Option<Vec<u8>> {
    let payload = postcard::to_allocvec(packet).ok()?;
    let total = BEACON_HEADER_LEN + payload.len();
    if total > MAX_BEACON_PACKET {
        return None;
    }
    let tag = integrity_tag(&payload);
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&BEACON_MAGIC);
    out.push(BEACON_WIRE_VERSION);
    out.extend_from_slice(&tag);
    out.extend_from_slice(&payload);
    Some(out)
}

pub fn decode_beacon(bytes: &[u8]) -> Option<BeaconPacket> {
    if bytes.len() < BEACON_HEADER_LEN || bytes.len() > MAX_BEACON_PACKET {
        return None;
    }
    if bytes[..4] != BEACON_MAGIC || bytes[4] != BEACON_WIRE_VERSION {
        return None;
    }
    let received_tag = &bytes[5..BEACON_HEADER_LEN];
    let payload = &bytes[BEACON_HEADER_LEN..];
    if integrity_tag(payload) != received_tag {
        return None;
    }
    let mut pkt: BeaconPacket = postcard::from_bytes(payload).ok()?;
    BeaconKind::from_u8(pkt.kind)?;
    if pkt.protocol != PROTOCOL_VERSION.major {
        return None;
    }
    pkt.name = pkt
        .name
        .map(|n| {
            n.chars()
                .filter(|c| !c.is_control())
                .take(MAX_NAME_LEN)
                .collect::<String>()
        })
        .filter(|n| !n.is_empty());
    pkt.version = pkt
        .version
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_VERSION_LEN)
        .collect();
    pkt.addrs.truncate(MAX_BEACON_ADDRS);
    Some(pkt)
}

#[derive(Clone, Debug)]
pub struct UdpBeaconConfig {
    pub bind_addr: SocketAddr,
    pub target_port: u16,
    /// When `Some`, sends broadcasts only to these explicit addresses (deterministic tests).
    pub fixed_targets: Option<Vec<SocketAddr>>,
    /// When `Some`, includes these IPv4 addresses in beacons instead of querying OS interfaces.
    pub advertised_ipv4s_override: Option<Vec<Ipv4Addr>>,
    pub announce_interval: Duration,
    pub peer_ttl: Duration,
}

impl Default for UdpBeaconConfig {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, UDP_BEACON_PORT)),
            target_port: UDP_BEACON_PORT,
            fixed_targets: None,
            advertised_ipv4s_override: None,
            announce_interval: Duration::from_secs(3),
            peer_ttl: Duration::from_secs(12),
        }
    }
}

enum BeaconCmd {
    Announce,
    Withdraw,
    Refresh,
    Shutdown,
}

struct PeerRecord {
    discovered: Discovered,
    last_seen: Instant,
}

type Subscribers = Arc<Mutex<Vec<mpsc::UnboundedSender<DiscoveryEvent>>>>;

pub struct UdpBeaconDiscovery {
    own_id: DeviceId,
    local_addr: SocketAddr,
    ad: Arc<Mutex<Option<Advertisement>>>,
    peers: Arc<Mutex<HashMap<DeviceId, PeerRecord>>>,
    subscribers: Subscribers,
    cmd: mpsc::UnboundedSender<BeaconCmd>,
}

fn bind_beacon_socket(bind_addr: SocketAddr) -> Result<UdpSocket, DiscoveryError> {
    let domain = match bind_addr {
        SocketAddr::V4(_) => Domain::IPV4,
        SocketAddr::V6(_) => Domain::IPV6,
    };
    let sock = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|e| DiscoveryError::Beacon(e.to_string()))?;
    let _ = sock.set_reuse_address(true);
    #[cfg(all(
        unix,
        not(target_os = "solaris"),
        not(target_os = "illumos"),
        not(target_os = "cygwin")
    ))]
    let _ = sock.set_reuse_port(true);
    let _ = sock.set_broadcast(true);
    sock.set_nonblocking(true)
        .map_err(|e| DiscoveryError::Beacon(e.to_string()))?;
    sock.bind(&bind_addr.into())
        .map_err(|e| DiscoveryError::Beacon(e.to_string()))?;
    let std_sock: std::net::UdpSocket = sock.into();
    UdpSocket::from_std(std_sock).map_err(|e| DiscoveryError::Beacon(e.to_string()))
}

impl UdpBeaconDiscovery {
    pub fn start(own_id: DeviceId) -> Result<Arc<Self>, DiscoveryError> {
        Self::start_with_config(own_id, UdpBeaconConfig::default())
    }

    pub fn start_with_config(
        own_id: DeviceId,
        config: UdpBeaconConfig,
    ) -> Result<Arc<Self>, DiscoveryError> {
        let socket = bind_beacon_socket(config.bind_addr)?;
        let local_addr = socket
            .local_addr()
            .map_err(|e| DiscoveryError::Beacon(e.to_string()))?;

        let ad: Arc<Mutex<Option<Advertisement>>> = Arc::default();
        let peers: Arc<Mutex<HashMap<DeviceId, PeerRecord>>> = Arc::default();
        let subscribers: Subscribers = Arc::default();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();

        tokio::spawn(beacon_loop(
            own_id,
            socket,
            config,
            ad.clone(),
            peers.clone(),
            subscribers.clone(),
            cmd_rx,
        ));

        Ok(Arc::new(Self {
            own_id,
            local_addr,
            ad,
            peers,
            subscribers,
            cmd: cmd_tx,
        }))
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }
}

fn build_packet(
    own_id: DeviceId,
    kind: BeaconKind,
    ad: Option<&Advertisement>,
    override_ips: Option<&[Ipv4Addr]>,
) -> BeaconPacket {
    let addrs: Vec<[u8; 4]> = match override_ips {
        Some(ips) => ips
            .iter()
            .take(MAX_BEACON_ADDRS)
            .map(|ip| ip.octets())
            .collect(),
        None => local_lan_ipv4s()
            .into_iter()
            .take(MAX_BEACON_ADDRS)
            .map(|ip| ip.octets())
            .collect(),
    };
    let (name, port, state) = match ad {
        Some(a) => (
            a.name
                .as_ref()
                .map(|n| n.chars().take(MAX_NAME_LEN).collect()),
            a.port,
            state_to_u8(a.state),
        ),
        None => (None, 0, state_to_u8(AdState::Left)),
    };
    BeaconPacket {
        kind: kind as u8,
        id: own_id.0,
        name,
        port,
        state,
        protocol: PROTOCOL_VERSION.major,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        addrs,
    }
}

async fn send_to_targets(socket: &UdpSocket, bytes: &[u8], targets: &[SocketAddr]) {
    for target in targets {
        if let Err(e) = socket.send_to(bytes, target).await {
            debug!(%target, "udp beacon send failed: {e}");
        }
    }
}

fn emit(subscribers: &Subscribers, ev: DiscoveryEvent) {
    let mut subs = subscribers.lock().unwrap_or_else(|p| p.into_inner());
    subs.retain(|s| s.send(ev.clone()).is_ok());
}

async fn beacon_loop(
    own_id: DeviceId,
    socket: UdpSocket,
    config: UdpBeaconConfig,
    ad_slot: Arc<Mutex<Option<Advertisement>>>,
    peers: Arc<Mutex<HashMap<DeviceId, PeerRecord>>>,
    subscribers: Subscribers,
    mut cmd_rx: mpsc::UnboundedReceiver<BeaconCmd>,
) {
    let mut recv_buf = [0u8; MAX_BEACON_PACKET + 64];
    let mut announce_tick = tokio::time::interval(config.announce_interval);
    announce_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut expiry_tick = tokio::time::interval(Duration::from_secs(1));
    expiry_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_reply = Instant::now()
        .checked_sub(REPLY_MIN_GAP)
        .unwrap_or_else(Instant::now);

    let targets = || -> Vec<SocketAddr> {
        config
            .fixed_targets
            .clone()
            .unwrap_or_else(|| local_broadcast_targets_v4(config.target_port))
    };

    // Send an initial probe on startup so already-running peers respond immediately.
    if let Some(probe) = encode_beacon(&build_packet(
        own_id,
        BeaconKind::Probe,
        None,
        config.advertised_ipv4s_override.as_deref(),
    )) {
        send_to_targets(&socket, &probe, &targets()).await;
    }

    loop {
        tokio::select! {
            recv = socket.recv_from(&mut recv_buf) => {
                let Ok((len, src)) = recv else { continue };
                let Some(pkt) = decode_beacon(&recv_buf[..len]) else { continue };
                let peer_id = DeviceId(pkt.id);
                if peer_id == own_id {
                    continue;
                }
                match BeaconKind::from_u8(pkt.kind) {
                    Some(BeaconKind::Probe) => {
                        if last_reply.elapsed() >= REPLY_MIN_GAP {
                            let current_ad = ad_slot.lock().unwrap_or_else(|p| p.into_inner()).clone();
                            if let Some(ad) = current_ad
                                && let Some(bytes) = encode_beacon(&build_packet(
                                    own_id,
                                    BeaconKind::Announce,
                                    Some(&ad),
                                    config.advertised_ipv4s_override.as_deref(),
                                ))
                            {
                                last_reply = Instant::now();
                                let _ = socket.send_to(&bytes, src).await;
                            }
                        }
                    }
                    Some(BeaconKind::Withdraw) => {
                        let removed = peers
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .remove(&peer_id)
                            .is_some();
                        if removed {
                            emit(&subscribers, DiscoveryEvent::Lost(peer_id));
                        }
                    }
                    Some(BeaconKind::Announce) => {
                        if pkt.port == 0 {
                            continue;
                        }
                        let mut raw_addrs = Vec::with_capacity(1 + pkt.addrs.len());
                        raw_addrs.push(SocketAddr::new(src.ip(), pkt.port));
                        for octets in pkt.addrs {
                            raw_addrs.push(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(octets)), pkt.port));
                        }
                        let addrs = sort_and_filter_peer_addrs(raw_addrs);
                        if addrs.is_empty() {
                            continue;
                        }
                        let found = Discovered {
                            id: peer_id,
                            name: pkt.name,
                            addrs,
                            state: state_from_u8(pkt.state),
                        };
                        let (is_new, changed) = {
                            let mut map = peers.lock().unwrap_or_else(|p| p.into_inner());
                            let is_new = !map.contains_key(&peer_id);
                            let changed = map
                                .get(&peer_id)
                                .is_none_or(|prev| prev.discovered != found);
                            map.insert(
                                peer_id,
                                PeerRecord {
                                    discovered: found.clone(),
                                    last_seen: Instant::now(),
                                },
                            );
                            (is_new, changed)
                        };
                        if changed {
                            emit(&subscribers, DiscoveryEvent::Found(found));
                        }
                        if is_new && last_reply.elapsed() >= REPLY_MIN_GAP {
                            let current_ad = ad_slot.lock().unwrap_or_else(|p| p.into_inner()).clone();
                            if let Some(ad) = current_ad
                                && let Some(bytes) = encode_beacon(&build_packet(
                                    own_id,
                                    BeaconKind::Announce,
                                    Some(&ad),
                                    config.advertised_ipv4s_override.as_deref(),
                                ))
                            {
                                last_reply = Instant::now();
                                let _ = socket.send_to(&bytes, src).await;
                            }
                        }
                    }
                    None => {}
                }
            }
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(BeaconCmd::Announce) => {
                        let current_ad = ad_slot.lock().unwrap_or_else(|p| p.into_inner()).clone();
                        if let Some(ad) = current_ad
                            && let Some(bytes) = encode_beacon(&build_packet(
                                own_id,
                                BeaconKind::Announce,
                                Some(&ad),
                                config.advertised_ipv4s_override.as_deref(),
                            ))
                        {
                            send_to_targets(&socket, &bytes, &targets()).await;
                        }
                    }
                    Some(BeaconCmd::Withdraw) => {
                        if let Some(bytes) = encode_beacon(&build_packet(
                            own_id,
                            BeaconKind::Withdraw,
                            None,
                            config.advertised_ipv4s_override.as_deref(),
                        )) {
                            let t = targets();
                            send_to_targets(&socket, &bytes, &t).await;
                        }
                    }
                    Some(BeaconCmd::Refresh) => {
                        let t = targets();
                        let current_ad = ad_slot.lock().unwrap_or_else(|p| p.into_inner()).clone();
                        if let Some(ad) = current_ad
                            && let Some(bytes) = encode_beacon(&build_packet(
                                own_id,
                                BeaconKind::Announce,
                                Some(&ad),
                                config.advertised_ipv4s_override.as_deref(),
                            ))
                        {
                            send_to_targets(&socket, &bytes, &t).await;
                        }
                        if let Some(probe) = encode_beacon(&build_packet(
                            own_id,
                            BeaconKind::Probe,
                            None,
                            config.advertised_ipv4s_override.as_deref(),
                        )) {
                            send_to_targets(&socket, &probe, &t).await;
                        }
                    }
                    Some(BeaconCmd::Shutdown) | None => return,
                }
            }
            _ = announce_tick.tick() => {
                let current_ad = ad_slot.lock().unwrap_or_else(|p| p.into_inner()).clone();
                if let Some(ad) = current_ad
                    && let Some(bytes) = encode_beacon(&build_packet(
                        own_id,
                        BeaconKind::Announce,
                        Some(&ad),
                        config.advertised_ipv4s_override.as_deref(),
                    ))
                {
                    send_to_targets(&socket, &bytes, &targets()).await;
                }
            }
            _ = expiry_tick.tick() => {
                let now = Instant::now();
                let expired: Vec<DeviceId> = {
                    let mut map = peers.lock().unwrap_or_else(|p| p.into_inner());
                    let stale: Vec<DeviceId> = map
                        .iter()
                        .filter(|(_, rec)| now.duration_since(rec.last_seen) > config.peer_ttl)
                        .map(|(id, _)| *id)
                        .collect();
                    for id in &stale {
                        map.remove(id);
                    }
                    stale
                };
                for id in expired {
                    emit(&subscribers, DiscoveryEvent::Lost(id));
                }
            }
        }
    }
}

impl Discovery for UdpBeaconDiscovery {
    fn advertise(&self, ad: &Advertisement) -> Result<(), DiscoveryError> {
        *self.ad.lock().unwrap_or_else(|p| p.into_inner()) = Some(ad.clone());
        let _ = self.cmd.send(BeaconCmd::Announce);
        Ok(())
    }

    fn withdraw(&self) {
        *self.ad.lock().unwrap_or_else(|p| p.into_inner()) = None;
        let _ = self.cmd.send(BeaconCmd::Withdraw);
    }

    fn subscribe(&self) -> mpsc::UnboundedReceiver<DiscoveryEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        let snapshot: Vec<Discovered> = self
            .peers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .map(|r| r.discovered.clone())
            .collect();
        for d in snapshot {
            let _ = tx.send(DiscoveryEvent::Found(d));
        }
        self.subscribers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(tx);
        rx
    }

    fn refresh_network(&self) {
        let _ = self.cmd.send(BeaconCmd::Refresh);
    }

    fn diagnostics(&self) -> DiscoveryDiagnostics {
        DiscoveryDiagnostics {
            mdns_active: false,
            udp_beacon_active: true,
            udp_beacon_port: self.local_addr.port(),
        }
    }
}

impl Drop for UdpBeaconDiscovery {
    fn drop(&mut self) {
        let _ = self.cmd.send(BeaconCmd::Withdraw);
        let _ = self.cmd.send(BeaconCmd::Shutdown);
        let _ = self.own_id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beacon_packet_roundtrip_integrity_and_sanitization() {
        let pkt = BeaconPacket {
            kind: BeaconKind::Announce as u8,
            id: [0x42; 32],
            name: Some("Studio\u{7}PC".into()),
            port: 47800,
            state: state_to_u8(AdState::Paused),
            protocol: PROTOCOL_VERSION.major,
            version: "0.2.0".into(),
            addrs: vec![[192, 168, 1, 10], [10, 0, 0, 5]],
        };
        let mut raw = encode_beacon(&pkt).expect("encode");
        let decoded = decode_beacon(&raw).expect("decode");
        assert_eq!(decoded.id, pkt.id);
        assert_eq!(decoded.name.as_deref(), Some("StudioPC"));
        assert_eq!(decoded.port, 47800);
        assert_eq!(state_from_u8(decoded.state), AdState::Paused);
        assert_eq!(decoded.addrs, pkt.addrs);

        // Corrupt a single byte -> rejected by integrity tag.
        let last = raw.len() - 1;
        raw[last] ^= 0xff;
        assert!(decode_beacon(&raw).is_none());

        // Garbage noise on UDP 47801 -> rejected.
        assert!(decode_beacon(b"hello world").is_none());
    }

    #[tokio::test]
    async fn udp_beacon_loopback_discovery_withdraw_and_refresh() {
        let (a_id, b_id) = (DeviceId([0xA1; 32]), DeviceId([0xB2; 32]));
        let probe_sock = UdpSocket::bind("127.0.0.1:0").await.expect("bind");
        let b_port = probe_sock.local_addr().expect("addr").port();
        drop(probe_sock);

        let a_probe = UdpSocket::bind("127.0.0.1:0").await.expect("bind");
        let a_port = a_probe.local_addr().expect("addr").port();
        drop(a_probe);

        let cfg_a = UdpBeaconConfig {
            bind_addr: SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, a_port)),
            target_port: b_port,
            fixed_targets: Some(vec![SocketAddr::V4(SocketAddrV4::new(
                Ipv4Addr::LOCALHOST,
                b_port,
            ))]),
            advertised_ipv4s_override: Some(vec![Ipv4Addr::new(192, 168, 50, 10)]),
            announce_interval: Duration::from_secs(10),
            peer_ttl: Duration::from_secs(5),
        };
        let cfg_b = UdpBeaconConfig {
            bind_addr: SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, b_port)),
            target_port: a_port,
            fixed_targets: Some(vec![SocketAddr::V4(SocketAddrV4::new(
                Ipv4Addr::LOCALHOST,
                a_port,
            ))]),
            advertised_ipv4s_override: Some(vec![Ipv4Addr::new(192, 168, 50, 20)]),
            announce_interval: Duration::from_secs(10),
            peer_ttl: Duration::from_secs(5),
        };

        let da = UdpBeaconDiscovery::start_with_config(a_id, cfg_a).expect("start a");
        let db = UdpBeaconDiscovery::start_with_config(b_id, cfg_b).expect("start b");
        let mut rx_a = da.subscribe();
        let mut rx_b = db.subscribe();

        db.advertise(&Advertisement {
            id: b_id,
            name: Some("Desktop-B".into()),
            port: 47800,
            state: AdState::Connected,
        })
        .expect("advertise b");

        let found_b = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Some(DiscoveryEvent::Found(d)) = rx_a.recv().await
                    && d.id == b_id
                {
                    return d;
                }
            }
        })
        .await
        .expect("A sees B via UDP beacon");
        assert_eq!(found_b.name.as_deref(), Some("Desktop-B"));
        assert_eq!(
            found_b.addrs[0],
            "192.168.50.20:47800"
                .parse::<SocketAddr>()
                .expect("lan ip first"),
            "LAN IPv4 must be prioritized ahead of loopback source"
        );

        da.advertise(&Advertisement {
            id: a_id,
            name: Some("Laptop-A".into()),
            port: 47802,
            state: AdState::Connected,
        })
        .expect("advertise a");
        da.refresh_network();

        let found_a = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Some(DiscoveryEvent::Found(d)) = rx_b.recv().await
                    && d.id == a_id
                {
                    return d;
                }
            }
        })
        .await
        .expect("B sees A after refresh_network");
        assert_eq!(found_a.name.as_deref(), Some("Laptop-A"));
        assert_eq!(found_a.addrs[0].port(), 47802);

        db.withdraw();
        let lost = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Some(DiscoveryEvent::Lost(id)) = rx_a.recv().await
                    && id == b_id
                {
                    return id;
                }
            }
        })
        .await
        .expect("A sees B lost on withdraw");
        assert_eq!(lost, b_id);
    }
}
