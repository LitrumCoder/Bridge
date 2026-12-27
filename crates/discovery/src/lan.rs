//! Combined multi-layer LAN discovery merging mDNS and UDP LAN Broadcast Beacon
//! with deduplication and VPN-safe address prioritization.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use bridge_protocol::DeviceId;
use tokio::sync::mpsc;
use tracing::warn;

use crate::beacon::{UDP_BEACON_PORT, UdpBeaconDiscovery};
use crate::iface::sort_and_filter_peer_addrs;
use crate::mdns::MdnsDiscovery;
use crate::{
    Advertisement, Discovered, Discovery, DiscoveryDiagnostics, DiscoveryError, DiscoveryEvent,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Mdns,
    Udp,
}

#[derive(Default)]
struct PeerSources {
    mdns: Option<Discovered>,
    udp: Option<Discovered>,
    last_emitted: Option<Discovered>,
}

impl PeerSources {
    fn merged(&self) -> Option<Discovered> {
        let primary = self.mdns.as_ref().or(self.udp.as_ref())?;
        let mut all_addrs = Vec::new();
        if let Some(m) = &self.mdns {
            all_addrs.extend_from_slice(&m.addrs);
        }
        if let Some(u) = &self.udp {
            all_addrs.extend_from_slice(&u.addrs);
        }
        let addrs = sort_and_filter_peer_addrs(all_addrs);
        let name = self
            .mdns
            .as_ref()
            .and_then(|d| d.name.clone())
            .or_else(|| self.udp.as_ref().and_then(|d| d.name.clone()));
        let state = self.udp.as_ref().map(|d| d.state).unwrap_or(primary.state);
        Some(Discovered {
            id: primary.id,
            name,
            addrs,
            state,
        })
    }
}

type Subscribers = Arc<Mutex<Vec<mpsc::UnboundedSender<DiscoveryEvent>>>>;

/// Multi-layer LAN discovery combining mDNS (`224.0.0.251:5353`) and UDP LAN Broadcast
/// Beacon (`47801/udp`). Deduplicates events per `DeviceId` and keeps a peer alive as
/// long as at least one layer observes it.
pub struct LanDiscovery {
    mdns: Option<Arc<dyn Discovery>>,
    udp: Option<Arc<dyn Discovery>>,
    udp_port: u16,
    peers: Arc<Mutex<HashMap<DeviceId, PeerSources>>>,
    subscribers: Subscribers,
}

impl LanDiscovery {
    /// Starts both mDNS and UDP Broadcast Beacon; succeeds if at least one layer starts.
    pub fn start(own_id: DeviceId) -> Result<Arc<Self>, DiscoveryError> {
        let mdns: Option<Arc<dyn Discovery>> = match MdnsDiscovery::start(own_id) {
            Ok(d) => Some(d),
            Err(e) => {
                warn!("mDNS discovery unavailable, continuing with UDP LAN beacon: {e}");
                None
            }
        };
        let (udp, udp_port): (Option<Arc<dyn Discovery>>, u16) =
            match UdpBeaconDiscovery::start(own_id) {
                Ok(d) => {
                    let port = d.local_addr().port();
                    (Some(d), port)
                }
                Err(e) => {
                    warn!("UDP LAN broadcast beacon unavailable, continuing with mDNS: {e}");
                    (None, UDP_BEACON_PORT)
                }
            };
        if mdns.is_none() && udp.is_none() {
            return Err(DiscoveryError::Mdns(
                "both mDNS and UDP LAN broadcast beacon failed to start".into(),
            ));
        }
        Ok(Self::from_backends(mdns, udp, udp_port))
    }

    pub fn from_backends(
        mdns: Option<Arc<dyn Discovery>>,
        udp: Option<Arc<dyn Discovery>>,
        udp_port: u16,
    ) -> Arc<Self> {
        let peers: Arc<Mutex<HashMap<DeviceId, PeerSources>>> = Arc::default();
        let subscribers: Subscribers = Arc::default();
        if let Some(m) = &mdns {
            spawn_forwarder(
                Source::Mdns,
                m.subscribe(),
                peers.clone(),
                subscribers.clone(),
            );
        }
        if let Some(u) = &udp {
            spawn_forwarder(
                Source::Udp,
                u.subscribe(),
                peers.clone(),
                subscribers.clone(),
            );
        }
        Arc::new(Self {
            mdns,
            udp,
            udp_port,
            peers,
            subscribers,
        })
    }

    pub fn mdns_active(&self) -> bool {
        self.mdns.is_some()
    }

    pub fn udp_beacon_active(&self) -> bool {
        self.udp.is_some()
    }

    pub fn udp_beacon_port(&self) -> u16 {
        self.udp_port
    }
}

fn spawn_forwarder(
    source: Source,
    mut rx: mpsc::UnboundedReceiver<DiscoveryEvent>,
    peers: Arc<Mutex<HashMap<DeviceId, PeerSources>>>,
    subscribers: Subscribers,
) {
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            let out = {
                let mut map = peers.lock().unwrap_or_else(|p| p.into_inner());
                match ev {
                    DiscoveryEvent::Found(mut d) => {
                        d.addrs = sort_and_filter_peer_addrs(d.addrs);
                        let entry = map.entry(d.id).or_default();
                        match source {
                            Source::Mdns => entry.mdns = Some(d),
                            Source::Udp => entry.udp = Some(d),
                        }
                        let merged = entry.merged();
                        if merged != entry.last_emitted {
                            entry.last_emitted = merged.clone();
                            merged.map(DiscoveryEvent::Found)
                        } else {
                            None
                        }
                    }
                    DiscoveryEvent::Lost(id) => {
                        let Some(entry) = map.get_mut(&id) else {
                            continue;
                        };
                        match source {
                            Source::Mdns => entry.mdns = None,
                            Source::Udp => entry.udp = None,
                        }
                        if let Some(merged) = entry.merged() {
                            if entry.last_emitted.as_ref() != Some(&merged) {
                                entry.last_emitted = Some(merged.clone());
                                Some(DiscoveryEvent::Found(merged))
                            } else {
                                None
                            }
                        } else {
                            map.remove(&id);
                            Some(DiscoveryEvent::Lost(id))
                        }
                    }
                }
            };
            if let Some(ev) = out {
                let mut subs = subscribers.lock().unwrap_or_else(|p| p.into_inner());
                subs.retain(|tx| tx.send(ev.clone()).is_ok());
            }
        }
    });
}

impl Discovery for LanDiscovery {
    fn advertise(&self, ad: &Advertisement) -> Result<(), DiscoveryError> {
        let mut any_ok = false;
        let mut last_err = None;
        for backend in [self.mdns.as_ref(), self.udp.as_ref()]
            .into_iter()
            .flatten()
        {
            match backend.advertise(ad) {
                Ok(()) => any_ok = true,
                Err(e) => last_err = Some(e),
            }
        }
        if any_ok {
            Ok(())
        } else {
            Err(last_err
                .unwrap_or_else(|| DiscoveryError::Mdns("no active discovery backend".into())))
        }
    }

    fn withdraw(&self) {
        if let Some(m) = &self.mdns {
            m.withdraw();
        }
        if let Some(u) = &self.udp {
            u.withdraw();
        }
    }

    fn subscribe(&self) -> mpsc::UnboundedReceiver<DiscoveryEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        let snapshot: Vec<Discovered> = self
            .peers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .filter_map(|p| p.last_emitted.clone())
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
        if let Some(m) = &self.mdns {
            m.refresh_network();
        }
        if let Some(u) = &self.udp {
            u.refresh_network();
        }
    }

    fn diagnostics(&self) -> DiscoveryDiagnostics {
        DiscoveryDiagnostics {
            mdns_active: self.mdns.is_some(),
            udp_beacon_active: self.udp.is_some(),
            udp_beacon_port: self.udp_port,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::time::Duration;

    use super::*;
    use crate::{AdState, MemoryBus};

    #[tokio::test]
    async fn lan_discovery_merges_and_deduplicates_both_layers() {
        let mdns_bus = MemoryBus::new();
        let udp_bus = MemoryBus::new();
        let (self_id, peer_id) = (DeviceId([1; 32]), DeviceId([2; 32]));

        let mdns_self = mdns_bus.endpoint(self_id, "192.168.1.10:47800".parse().expect("a"));
        let udp_self = udp_bus.endpoint(self_id, "192.168.1.10:47800".parse().expect("a"));
        let mdns_peer = mdns_bus.endpoint(peer_id, "172.19.0.1:47800".parse().expect("vpn"));
        let udp_peer = udp_bus.endpoint(peer_id, "192.168.1.25:47800".parse().expect("lan"));

        let lan = LanDiscovery::from_backends(Some(mdns_self), Some(udp_self), UDP_BEACON_PORT);
        let mut rx = lan.subscribe();

        let ad = Advertisement {
            id: peer_id,
            name: Some("Peer".into()),
            port: 47800,
            state: AdState::Connected,
        };
        mdns_peer.advertise(&ad).expect("mdns");
        let first = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("first")
            .expect("event");
        assert!(matches!(first, DiscoveryEvent::Found(d) if d.id == peer_id));

        udp_peer.advertise(&ad).expect("udp");
        let merged = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("merged")
            .expect("event");
        match merged {
            DiscoveryEvent::Found(d) => {
                assert_eq!(d.id, peer_id);
                assert_eq!(
                    d.addrs[0],
                    "192.168.1.25:47800".parse::<SocketAddr>().expect("lan"),
                    "physical LAN IPv4 must be sorted ahead of 172.19.0.1"
                );
                assert_eq!(d.addrs.len(), 2);
            }
            other => panic!("expected Found, got {other:?}"),
        }

        // Duplicate advertise does not produce spurious event.
        udp_peer.advertise(&ad).expect("udp dup");
        assert!(
            tokio::time::timeout(Duration::from_millis(120), rx.recv())
                .await
                .is_err(),
            "duplicate announcement must be deduplicated"
        );

        // Withdrawing one backend keeps peer alive via the other backend.
        mdns_peer.withdraw();
        let after_one = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("after one")
            .expect("event");
        assert!(matches!(after_one, DiscoveryEvent::Found(d) if d.addrs.len() == 1));

        // Withdrawing the second backend emits Lost.
        udp_peer.withdraw();
        let lost = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("lost")
            .expect("event");
        assert_eq!(lost, DiscoveryEvent::Lost(peer_id));
    }
}
