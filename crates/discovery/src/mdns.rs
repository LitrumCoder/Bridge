//! mDNS / DNS-SD implementation on `mdns-sd` (pure Rust, Apache-2.0 OR MIT).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use bridge_protocol::DeviceId;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use tokio::sync::mpsc;
use tracing::debug;

use crate::iface::{local_lan_ipv4s, sort_and_filter_peer_addrs};
use crate::{
    Advertisement, Discovered, Discovery, DiscoveryDiagnostics, DiscoveryError, DiscoveryEvent,
    SERVICE_TYPE, instance_name, parse_txt, txt_properties,
};

type Subscribers = Arc<Mutex<Vec<mpsc::UnboundedSender<DiscoveryEvent>>>>;

enum MdnsCmd {
    Rebrowse,
    Shutdown,
}

pub struct MdnsDiscovery {
    daemon: ServiceDaemon,
    own: Mutex<Option<String>>,
    last_ad: Mutex<Option<Advertisement>>,
    peers: Arc<Mutex<HashMap<DeviceId, Discovered>>>,
    subscribers: Subscribers,
    cmd: mpsc::UnboundedSender<MdnsCmd>,
}

impl MdnsDiscovery {
    /// Starts the mDNS responder and browser. Must run inside a tokio runtime.
    pub fn start(own_id: DeviceId) -> Result<Arc<Self>, DiscoveryError> {
        let daemon = ServiceDaemon::new().map_err(|e| DiscoveryError::Mdns(e.to_string()))?;
        let _ = daemon.set_ip_check_interval(1);
        let initial_events = daemon
            .browse(SERVICE_TYPE)
            .map_err(|e| DiscoveryError::Mdns(e.to_string()))?;
        let subscribers: Subscribers = Arc::default();
        let peers: Arc<Mutex<HashMap<DeviceId, Discovered>>> = Arc::default();
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel();

        let subs = subscribers.clone();
        let peers_bg = peers.clone();
        let daemon_bg = daemon.clone();
        tokio::spawn(async move {
            let mut events = initial_events;
            // fullname → device, to translate removals.
            let mut known: HashMap<String, DeviceId> = HashMap::new();
            loop {
                tokio::select! {
                    ev = events.recv_async() => {
                        let Ok(event) = ev else {
                            // Channel closed; wait for rebrowse or shutdown.
                            match cmd_rx.recv().await {
                                Some(MdnsCmd::Rebrowse) => {
                                    let _ = daemon_bg.stop_browse(SERVICE_TYPE);
                                    if let Ok(next) = daemon_bg.browse(SERVICE_TYPE) {
                                        events = next;
                                    }
                                }
                                _ => break,
                            }
                            continue;
                        };
                        let mapped = match event {
                            ServiceEvent::ServiceResolved(info) => {
                                let raw_addrs: Vec<SocketAddr> = info
                                    .addresses
                                    .iter()
                                    .map(|a| SocketAddr::new(a.to_ip_addr(), info.port))
                                    .collect();
                                let addrs = sort_and_filter_peer_addrs(raw_addrs);
                                let found = parse_txt(
                                    |k| info.get_property_val_str(k).map(str::to_owned),
                                    addrs,
                                );
                                match found {
                                    Some(d) if d.id != own_id && !d.addrs.is_empty() => {
                                        known.insert(info.fullname.clone(), d.id);
                                        peers_bg
                                            .lock()
                                            .unwrap_or_else(|p| p.into_inner())
                                            .insert(d.id, d.clone());
                                        Some(DiscoveryEvent::Found(d))
                                    }
                                    _ => None,
                                }
                            }
                            ServiceEvent::ServiceRemoved(_, fullname) => {
                                known.remove(&fullname).map(|id| {
                                    peers_bg
                                        .lock()
                                        .unwrap_or_else(|p| p.into_inner())
                                        .remove(&id);
                                    DiscoveryEvent::Lost(id)
                                })
                            }
                            other => {
                                debug!(?other, "mdns event");
                                None
                            }
                        };
                        if let Some(ev) = mapped {
                            let mut s = subs.lock().unwrap_or_else(|p| p.into_inner());
                            s.retain(|tx| tx.send(ev.clone()).is_ok());
                        }
                    }
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(MdnsCmd::Rebrowse) => {
                                let _ = daemon_bg.stop_browse(SERVICE_TYPE);
                                match daemon_bg.browse(SERVICE_TYPE) {
                                    Ok(next) => events = next,
                                    Err(e) => debug!("mdns rebrowse failed: {e}"),
                                }
                            }
                            Some(MdnsCmd::Shutdown) | None => break,
                        }
                    }
                }
            }
        });

        Ok(Arc::new(Self {
            daemon,
            own: Mutex::new(None),
            last_ad: Mutex::new(None),
            peers,
            subscribers,
            cmd: cmd_tx,
        }))
    }

    fn register_ad(&self, ad: &Advertisement) -> Result<(), DiscoveryError> {
        let instance = instance_name(&ad.id);
        let host = format!("{instance}.local.");
        let lan_ips = local_lan_ipv4s();
        let info = if lan_ips.is_empty() {
            ServiceInfo::new(
                SERVICE_TYPE,
                &instance,
                &host,
                "",
                ad.port,
                txt_properties(ad),
            )
            .map_err(|e| DiscoveryError::Mdns(e.to_string()))?
            .enable_addr_auto()
        } else {
            let ips_csv = lan_ips
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",");
            ServiceInfo::new(
                SERVICE_TYPE,
                &instance,
                &host,
                ips_csv.as_str(),
                ad.port,
                txt_properties(ad),
            )
            .map_err(|e| DiscoveryError::Mdns(e.to_string()))?
        };
        let fullname = info.get_fullname().to_owned();
        self.daemon
            .register(info)
            .map_err(|e| DiscoveryError::Mdns(e.to_string()))?;
        *self.own.lock().unwrap_or_else(|p| p.into_inner()) = Some(fullname);
        Ok(())
    }
}

impl Discovery for MdnsDiscovery {
    fn advertise(&self, ad: &Advertisement) -> Result<(), DiscoveryError> {
        *self.last_ad.lock().unwrap_or_else(|p| p.into_inner()) = Some(ad.clone());
        self.register_ad(ad)
    }

    fn withdraw(&self) {
        *self.last_ad.lock().unwrap_or_else(|p| p.into_inner()) = None;
        if let Some(fullname) = self.own.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = self.daemon.unregister(&fullname);
        }
    }

    fn subscribe(&self) -> mpsc::UnboundedReceiver<DiscoveryEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        let snapshot: Vec<Discovered> = self
            .peers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .cloned()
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
        let current = self
            .last_ad
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(ad) = current
            && let Err(e) = self.register_ad(&ad)
        {
            debug!("mdns re-advertise on network change failed: {e}");
        }
        let _ = self.cmd.send(MdnsCmd::Rebrowse);
    }

    fn diagnostics(&self) -> DiscoveryDiagnostics {
        DiscoveryDiagnostics {
            mdns_active: true,
            udp_beacon_active: false,
            udp_beacon_port: 0,
        }
    }
}

impl Drop for MdnsDiscovery {
    fn drop(&mut self) {
        self.withdraw();
        let _ = self.cmd.send(MdnsCmd::Shutdown);
        let _ = self.daemon.shutdown();
    }
}
