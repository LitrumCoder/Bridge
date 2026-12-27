//! Trust store (ADR-0004): paired devices, their permissions and last known addresses,
//! persisted as `trust.toml` in the data directory.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bridge_protocol::{DeviceId, PermissionId};
use bridge_transport::TrustPolicy;
use serde::{Deserialize, Serialize};
use tracing::warn;

pub const ALL_PERMISSIONS: [PermissionId; 5] = [
    PermissionId::INPUT,
    PermissionId::FILES,
    PermissionId::CLIPBOARD,
    PermissionId::MIDI,
    PermissionId::CONTROL,
];
const MAX_ADDRS: usize = 8;
const MAX_MACS: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct TrustedPeer {
    pub id: DeviceId,
    pub name: Option<String>,
    /// What we allow this peer to do to us.
    pub granted: Vec<PermissionId>,
    /// Last addresses the peer was reached at, newest first (manual add by IP lands here).
    pub addrs: Vec<SocketAddr>,
    /// Observed LAN MAC addresses for the peer (newest first, optional hardware hint).
    pub mac_addrs: Vec<String>,
    pub added_at: u64,
    pub last_seen: Option<u64>,
    /// Optional unix-timestamp expiry after which trust lapses until re-paired.
    pub expires_at: Option<u64>,
}

impl TrustedPeer {
    /// Own devices get everything by default (ARCHITECTURE §9).
    pub fn own_device(id: DeviceId) -> Self {
        Self {
            id,
            name: None,
            granted: ALL_PERMISSIONS.to_vec(),
            addrs: Vec::new(),
            mac_addrs: Vec::new(),
            added_at: unix_now(),
            last_seen: None,
            expires_at: None,
        }
    }

    /// Whether this record has passed its configured expiration time.
    pub fn is_expired(&self, now: u64) -> bool {
        self.expires_at.is_some_and(|exp| now >= exp)
    }
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    #[serde(default, rename = "device")]
    devices: Vec<Record>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    granted: Vec<u16>,
    #[serde(default)]
    addrs: Vec<SocketAddr>,
    #[serde(default)]
    mac_addrs: Vec<String>,
    added_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_seen: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expires_at: Option<u64>,
}

#[derive(Default)]
struct State {
    peers: HashMap<DeviceId, TrustedPeer>,
    pairing_until: Option<Instant>,
}

#[derive(Default)]
pub struct TrustStore {
    state: Mutex<State>,
    path: Option<PathBuf>,
}

impl TrustStore {
    /// A store that lives only in memory (tests).
    pub fn new(peers: impl IntoIterator<Item = TrustedPeer>) -> Arc<Self> {
        let peers = peers.into_iter().map(|p| (p.id, p)).collect();
        Arc::new(Self {
            state: Mutex::new(State {
                peers,
                pairing_until: None,
            }),
            path: None,
        })
    }

    /// Loads `path` (a missing file means an empty store) and saves back on changes.
    pub fn open(path: &Path) -> std::io::Result<Arc<Self>> {
        let file: File = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => File::default(),
            Err(e) => return Err(e),
        };
        let mut peers = HashMap::new();
        for r in file.devices {
            let Some(id) = DeviceId::from_base32(&r.id) else {
                warn!(id = r.id, "skipping malformed trust record");
                continue;
            };
            peers.insert(
                id,
                TrustedPeer {
                    id,
                    name: r.name,
                    granted: r.granted.into_iter().map(PermissionId).collect(),
                    addrs: r.addrs,
                    mac_addrs: r.mac_addrs,
                    added_at: r.added_at,
                    last_seen: r.last_seen,
                    expires_at: r.expires_at,
                },
            );
        }
        Ok(Arc::new(Self {
            state: Mutex::new(State {
                peers,
                pairing_until: None,
            }),
            path: Some(path.to_path_buf()),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn get(&self, id: &DeviceId) -> Option<TrustedPeer> {
        self.lock().peers.get(id).cloned()
    }

    pub fn all(&self) -> Vec<TrustedPeer> {
        let mut v: Vec<TrustedPeer> = self.lock().peers.values().cloned().collect();
        v.sort_by_key(|p| p.id);
        v
    }

    pub fn insert(&self, peer: TrustedPeer) {
        self.lock().peers.insert(peer.id, peer);
        self.save();
    }

    pub fn remove(&self, id: &DeviceId) -> bool {
        let removed = self.lock().peers.remove(id).is_some();
        if removed {
            self.save();
        }
        removed
    }

    /// Applies `f` to an existing record and saves; returns false if unknown.
    pub fn update(&self, id: &DeviceId, f: impl FnOnce(&mut TrustedPeer)) -> bool {
        let found = self.lock().peers.get_mut(id).map(f).is_some();
        if found {
            self.save();
        }
        found
    }

    pub fn note_seen(&self, id: &DeviceId, name: &str, addr: Option<SocketAddr>) {
        let mac = match addr {
            Some(SocketAddr::V4(v4)) => {
                bridge_platform::network::peer_mac_for_ip(*v4.ip()).map(format_mac)
            }
            _ => None,
        };
        self.update(id, |p| {
            p.name = Some(name.to_owned());
            p.last_seen = Some(unix_now());
            if let Some(a) = addr {
                p.addrs.retain(|x| *x != a);
                p.addrs.insert(0, a);
                p.addrs.truncate(MAX_ADDRS);
            }
            if let Some(m) = mac {
                record_mac(&mut p.mac_addrs, m);
            }
        });
    }

    /// Records a normalized MAC address for an existing trusted peer.
    pub fn note_mac(&self, id: &DeviceId, mac: &str) -> bool {
        let normalized = mac.trim().to_ascii_lowercase();
        if normalized.is_empty() {
            return false;
        }
        self.update(id, |p| record_mac(&mut p.mac_addrs, normalized))
    }

    /// Records binary LAN MAC addresses reported in peer `DeviceTelemetry`.
    /// Only writes `trust.toml` when the stored MAC list actually changes.
    pub fn note_lan_macs(&self, id: &DeviceId, macs: &[[u8; 6]]) -> bool {
        let formatted: Vec<String> = macs
            .iter()
            .copied()
            .filter(|m| *m != [0; 6] && *m != [0xff; 6])
            .map(format_mac)
            .collect();
        if formatted.is_empty() {
            return false;
        }
        let changed = {
            let mut state = self.lock();
            let Some(peer) = state.peers.get_mut(id) else {
                return false;
            };
            let before = peer.mac_addrs.clone();
            // Insert in reverse order so the first reported MAC stays at index 0.
            for m in formatted.into_iter().rev() {
                record_mac(&mut peer.mac_addrs, m);
            }
            peer.mac_addrs != before
        };
        if changed {
            self.save();
        }
        changed
    }

    /// Updates stored addresses for an existing trusted peer from discovery (e.g. after a
    /// DHCP lease change), placing newly discovered LAN IPv4 addresses first. Saves to disk
    /// only when the address list actually changes.
    pub fn note_discovered_addrs(&self, id: &DeviceId, discovered: &[SocketAddr]) -> bool {
        let prioritized = bridge_discovery::sort_and_filter_peer_addrs(discovered.iter().copied());
        if prioritized.is_empty() {
            return false;
        }
        let changed = {
            let mut state = self.lock();
            let Some(peer) = state.peers.get_mut(id) else {
                return false;
            };
            let mut merged = prioritized;
            for existing in &peer.addrs {
                if !merged.contains(existing) {
                    merged.push(*existing);
                }
            }
            merged.truncate(MAX_ADDRS);
            if peer.addrs == merged {
                false
            } else {
                peer.addrs = merged;
                true
            }
        };
        if changed {
            self.save();
        }
        changed
    }

    /// Sets or clears the unix-timestamp expiry of an existing trusted peer.
    pub fn set_expires_at(&self, id: &DeviceId, expires_at: Option<u64>) -> bool {
        self.update(id, |p| p.expires_at = expires_at)
    }

    /// Removes all peers whose `expires_at` timestamp has passed; returns how many were removed.
    pub fn purge_expired(&self) -> usize {
        let now = unix_now();
        let removed = {
            let mut state = self.lock();
            let before = state.peers.len();
            state.peers.retain(|_, p| !p.is_expired(now));
            before - state.peers.len()
        };
        if removed > 0 {
            self.save();
        }
        removed
    }

    /// Lets unknown certificates through TLS until `until` (pairing window).
    pub fn set_pairing_until(&self, until: Option<Instant>) {
        self.lock().pairing_until = until;
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        let file = File {
            devices: self
                .all()
                .into_iter()
                .map(|p| Record {
                    id: p.id.to_base32(),
                    name: p.name,
                    granted: p.granted.iter().map(|g| g.0).collect(),
                    addrs: p.addrs,
                    mac_addrs: p.mac_addrs,
                    added_at: p.added_at,
                    last_seen: p.last_seen,
                    expires_at: p.expires_at,
                })
                .collect(),
        };
        let result = toml::to_string_pretty(&file)
            .map_err(|e| std::io::Error::other(e.to_string()))
            .and_then(|text| write_atomic(path, text.as_bytes()));
        if let Err(e) = result {
            warn!(path = %path.display(), "cannot save the trust store: {e}");
        }
    }
}

impl TrustPolicy for TrustStore {
    fn is_trusted(&self, id: &DeviceId) -> bool {
        let now = unix_now();
        self.lock()
            .peers
            .get(id)
            .is_some_and(|p| !p.is_expired(now))
    }

    fn pairing_open(&self) -> bool {
        self.lock()
            .pairing_until
            .is_some_and(|u| Instant::now() < u)
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn format_mac(mac: [u8; 6]) -> String {
    format!(
        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    )
}

fn record_mac(macs: &mut Vec<String>, mac: String) {
    macs.retain(|x| *x != mac);
    macs.insert(0, mac);
    macs.truncate(MAX_MACS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_persists_and_reloads() {
        let dir = std::env::temp_dir().join(format!("bridge-trust-{}", std::process::id()));
        let path = dir.join("trust.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let store = TrustStore::open(&path).expect("empty store");
        let id = DeviceId([4; 32]);
        store.insert(TrustedPeer::own_device(id));
        store.note_seen(
            &id,
            "Ноутбук",
            Some("192.168.1.7:47800".parse().expect("addr")),
        );
        assert!(store.update(&id, |p| p.granted = vec![PermissionId::FILES]));

        let again = TrustStore::open(&path).expect("reload");
        let p = again.get(&id).expect("persisted");
        assert_eq!(p.name.as_deref(), Some("Ноутбук"));
        assert_eq!(p.granted, vec![PermissionId::FILES]);
        assert_eq!(p.addrs.len(), 1);
        assert!(again.is_trusted(&id));
        assert!(again.remove(&id));
        assert!(!TrustStore::open(&path).expect("reload").is_trusted(&id));
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn pairing_window_controls_tls_policy() {
        let store = TrustStore::new([]);
        assert!(!store.pairing_open());
        store.set_pairing_until(Some(Instant::now() + std::time::Duration::from_secs(60)));
        assert!(store.pairing_open());
        store.set_pairing_until(None);
        assert!(!store.pairing_open());
    }

    #[test]
    fn mac_addrs_persist_dedup_and_cap() {
        let dir = std::env::temp_dir().join(format!("bridge-trust-mac-{}", std::process::id()));
        let path = dir.join("trust.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let store = TrustStore::open(&path).expect("store");
        let id = DeviceId([8; 32]);
        store.insert(TrustedPeer::own_device(id));
        for mac in [
            "aa:bb:cc:dd:ee:01",
            "AA:BB:CC:DD:EE:02",
            "aa:bb:cc:dd:ee:03",
            "aa:bb:cc:dd:ee:04",
            "aa:bb:cc:dd:ee:05",
            "aa:bb:cc:dd:ee:02",
        ] {
            assert!(store.note_mac(&id, mac));
        }

        let reloaded = TrustStore::open(&path).expect("reload");
        let p = reloaded.get(&id).expect("peer");
        assert_eq!(
            p.mac_addrs,
            vec![
                "aa:bb:cc:dd:ee:02",
                "aa:bb:cc:dd:ee:05",
                "aa:bb:cc:dd:ee:04",
                "aa:bb:cc:dd:ee:03",
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expired_peer_is_rejected_and_purged() {
        let dir = std::env::temp_dir().join(format!("bridge-trust-exp-{}", std::process::id()));
        let path = dir.join("trust.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let store = TrustStore::open(&path).expect("store");
        let expired_id = DeviceId([1; 32]);
        let fresh_id = DeviceId([2; 32]);
        store.insert(TrustedPeer::own_device(expired_id));
        store.insert(TrustedPeer::own_device(fresh_id));
        let now = unix_now();
        assert!(store.set_expires_at(&expired_id, Some(now.saturating_sub(1))));
        assert!(store.set_expires_at(&fresh_id, Some(now + 3600)));

        assert!(!store.is_trusted(&expired_id));
        assert!(store.is_trusted(&fresh_id));
        assert_eq!(store.purge_expired(), 1);
        assert!(store.get(&expired_id).is_none());
        assert!(store.get(&fresh_id).is_some());

        let reloaded = TrustStore::open(&path).expect("reload");
        assert!(reloaded.get(&expired_id).is_none());
        assert!(reloaded.get(&fresh_id).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovered_dhcp_addrs_update_and_persist_idempotently() {
        let dir = std::env::temp_dir().join(format!("bridge-trust-dhcp-{}", std::process::id()));
        let path = dir.join("trust.toml");
        let _ = std::fs::remove_dir_all(&dir);
        let store = TrustStore::open(&path).expect("store");
        let id = DeviceId([0x55; 32]);
        let mut peer = TrustedPeer::own_device(id);
        peer.addrs = vec!["192.168.1.10:47800".parse().expect("old")];
        store.insert(peer);

        let new_ip: SocketAddr = "192.168.1.99:47800".parse().expect("new");
        let vpn_ip: SocketAddr = "172.19.0.1:47800".parse().expect("vpn");
        assert!(store.note_discovered_addrs(&id, &[vpn_ip, new_ip]));
        assert!(
            !store.note_discovered_addrs(&id, &[vpn_ip, new_ip]),
            "identical discovery addresses must not trigger redundant saves"
        );

        let reloaded = TrustStore::open(&path).expect("reload");
        let p = reloaded.get(&id).expect("peer");
        assert_eq!(p.addrs[0], new_ip, "new LAN IP must become primary address");
        assert!(
            p.addrs
                .contains(&"192.168.1.10:47800".parse().expect("old"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
