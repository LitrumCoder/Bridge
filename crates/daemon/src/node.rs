//! Async driver around the sans-IO [`Core`]: owns connections and streams, feeds the
//! core with frames and time, executes its actions (ARCHITECTURE §2.2, ADR-0001).

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bridge_core::state::{DeviceStateMachine, NetworkFingerprint, NetworkProfile, StateCommand};
use bridge_core::{
    Action, ConnId, ConnectInfo, Core, CoreConfig, CoreEvent, Entropy, Feature, FeatureRegistry,
    Micros, PairingSecret, PeerInfo, RegistryError, Role,
};
use bridge_discovery::{
    AdState, Advertisement, Discovered, Discovery, DiscoveryDiagnostics, DiscoveryEvent,
    local_lan_ipv4s, sort_and_filter_peer_addrs,
};
use bridge_ipc::{IncomingPairRequest, NodeStatus, PeerStatus};
use bridge_protocol::control::{
    ClientHello, ControlMessage, DeviceState, Intent, Reject, ServerHello, StateReason,
};
use bridge_protocol::{
    BoundedString, BoundedVec, ChannelClass, CloseCode, DeviceId, Envelope, FrameDecoder,
    PROTOCOL_VERSION, PermissionId, Platform, ProtocolVersion, SessionToken, base32_encode,
    check_compatibility, encode_frame,
};
use bridge_transport::{
    CloseInfo, ClosedBy, Connection, ExpectedPeer, PeerAddr, QuicOptions, QuicTransport,
    RecvStream, SendStream, Transport, TransportError, TrustPolicy,
};
use bytes::Bytes;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::Instant;
use tracing::{debug, info, warn};

use crate::bulk::BulkHub;
use crate::license_store::LicenseStore;
use crate::pairing_uri::PairingInvite;
use crate::trust::{ALL_PERMISSIONS, TrustStore, TrustedPeer, unix_now};

/// Message reported when a 3rd simultaneous peer connection is softly gated on the Free tier.
pub const FREE_DEVICE_LIMIT_MSG: &str = "Bridge Free supports up to 2 simultaneous devices; activate Bridge Pro (`bridge license activate <KEY>`) for unlimited devices";

const MAX_BACKOFF: Duration = Duration::from_secs(5);
const STABLE_CONNECTION: Duration = Duration::from_secs(10);
const PAIR_TIMEOUT: Duration = Duration::from_secs(15);
const PAIR_APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);
const HAPPY_EYEBALLS_STAGGER: Duration = Duration::from_millis(150);
const CONNECT_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_PENDING_PAIRINGS: usize = 8;

/// Derives an 8-character symmetric Short Authentication String (SAS) bound to both
/// devices' TLS identities, for human comparison during confirmation-based pairing.
pub fn derive_pairing_sas(a: DeviceId, b: DeviceId) -> String {
    let (first, second) = if a.0 <= b.0 { (a.0, b.0) } else { (b.0, a.0) };
    let mut input = Vec::with_capacity(20 + 64);
    input.extend_from_slice(b"bridge-pair-sas-v1:");
    input.extend_from_slice(&first);
    input.extend_from_slice(&second);
    let digest = ring::digest::digest(&ring::digest::SHA256, &input);
    let encoded = base32_encode(&digest.as_ref()[..5]);
    encoded
        .chars()
        .take(8)
        .collect::<String>()
        .to_ascii_uppercase()
}

fn platform_label(p: Platform) -> String {
    if p == Platform::WINDOWS {
        "windows".into()
    } else if p == Platform::MACOS {
        "macos".into()
    } else if p == Platform::LINUX {
        "linux".into()
    } else if p == Platform::ANDROID {
        "android".into()
    } else {
        "unknown".into()
    }
}

#[derive(Clone, Debug)]
pub enum NodeEvent {
    Core(CoreEvent),
    /// A dial target gave up for good (not paired, revoked, incompatible).
    DialStopped {
        addr: SocketAddr,
        peer: DeviceId,
        reason: String,
    },
    Nearby(DiscoveryEvent),
    StateChanged(DeviceState),
    IncomingPairingRequest(IncomingPairRequest),
}

#[derive(Debug, thiserror::Error)]
pub enum NodeError {
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error("the node has stopped")]
    Stopped,
    #[error("{0}")]
    Pairing(String),
}

/// OS randomness for the core (pairing codes, SPAKE2 scalars).
struct OsEntropy(ring::rand::SystemRandom);

impl Entropy for OsEntropy {
    fn fill(&mut self, buf: &mut [u8]) {
        ring::rand::SecureRandom::fill(&self.0, buf)
            .expect("the OS random number generator failed");
    }
}

/// Lets code outside the network loop (an OS hook thread, the UI) hand events to one
/// feature; they arrive in `Feature::on_local`.
#[derive(Clone)]
pub struct LocalSender {
    feature: bridge_protocol::FeatureId,
    input: mpsc::UnboundedSender<Input>,
}

impl LocalSender {
    pub fn post(&self, event: impl std::any::Any + Send) {
        let _ = self.input.send(Input::Local {
            feature: self.feature,
            event: Box::new(event),
        });
    }

    /// The same, as the plain closure features take.
    pub fn into_post(self) -> bridge_core::LocalPost {
        Arc::new(move |event| {
            let _ = self.input.send(Input::Local {
                feature: self.feature,
                event,
            });
        })
    }
}

pub struct NodeBuilder {
    name: String,
    platform: Platform,
    registry: FeatureRegistry,
    trust: Arc<TrustStore>,
    protocol: ProtocolVersion,
    discovery: Option<Arc<dyn Discovery>>,
    hide_name: bool,
    entropy: Option<Box<dyn Entropy>>,
    screens: Vec<bridge_core::LocalScreen>,
    input_tx: mpsc::UnboundedSender<Input>,
    input_rx: mpsc::UnboundedReceiver<Input>,
    bulk: Arc<BulkHub>,
    profiles: Vec<NetworkProfile>,
    profiles_path: Option<std::path::PathBuf>,
    license: Option<Arc<LicenseStore>>,
}

impl NodeBuilder {
    pub fn new(name: impl Into<String>, trust: Arc<TrustStore>) -> Self {
        let (input_tx, input_rx) = mpsc::unbounded_channel();
        Self {
            name: name.into(),
            platform: Platform::current(),
            registry: FeatureRegistry::new(),
            trust,
            protocol: PROTOCOL_VERSION,
            discovery: None,
            hide_name: false,
            entropy: None,
            screens: Vec::new(),
            input_tx,
            input_rx,
            bulk: Arc::default(),
            profiles: Vec::new(),
            profiles_path: None,
            license: None,
        }
    }

    /// Attaches a persistent offline license / trial store for tier entitlements.
    pub fn license(mut self, license: Arc<LicenseStore>) -> Self {
        self.license = Some(license);
        self
    }

    /// Saved network profiles, and where to keep them when they change.
    pub fn profiles(
        mut self,
        profiles: Vec<NetworkProfile>,
        path: Option<std::path::PathBuf>,
    ) -> Self {
        self.profiles = profiles;
        self.profiles_path = path;
        self
    }

    /// File-data streams to and from peers (bulk connections, ADR-0002).
    pub fn bulk(
        &self,
    ) -> (
        Arc<dyn bridge_transport::BulkLink>,
        bridge_transport::BulkIncoming,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        self.bulk.set_incoming(tx);
        (self.bulk.clone(), rx)
    }

    /// A channel into `feature` that can be created before the node starts.
    pub fn local_sender(&self, feature: bridge_protocol::FeatureId) -> LocalSender {
        LocalSender {
            feature,
            input: self.input_tx.clone(),
        }
    }

    /// This device's monitors, written into the shared layout at start.
    pub fn screens(mut self, screens: Vec<bridge_core::LocalScreen>) -> Self {
        self.screens = screens;
        self
    }

    pub fn feature(mut self, feature: impl Feature) -> Result<Self, RegistryError> {
        self.registry.register(Box::new(feature))?;
        Ok(self)
    }

    pub fn discovery(mut self, discovery: Arc<dyn Discovery>) -> Self {
        self.discovery = Some(discovery);
        self
    }

    /// Overrides the advertised platform (e.g. Android FFI host simulation in tests).
    pub fn platform(mut self, platform: Platform) -> Self {
        self.platform = platform;
        self
    }

    /// Announce only the fingerprint, not the device name (privacy setting).
    pub fn hide_name(mut self, hide: bool) -> Self {
        self.hide_name = hide;
        self
    }

    /// Overrides the advertised protocol version (compatibility tests only).
    pub fn protocol_version(mut self, version: ProtocolVersion) -> Self {
        self.protocol = version;
        self
    }

    /// Replaces OS randomness (deterministic tests only).
    pub fn entropy(mut self, entropy: Box<dyn Entropy>) -> Self {
        self.entropy = Some(entropy);
        self
    }

    /// Starts the node on an already bound transport. Must run inside a tokio runtime.
    pub fn start(self, transport: QuicTransport) -> Result<NodeHandle, NodeError> {
        let device_id = transport.identity().id();
        let PeerAddr::Ip(listen) = transport.local_addr()?;
        let entropy = self
            .entropy
            .unwrap_or_else(|| Box::new(OsEntropy(ring::rand::SystemRandom::new())));
        let mut core = Core::new(
            CoreConfig {
                device_id,
                name: self.name.clone(),
                platform: self.platform,
                app_version: env!("CARGO_PKG_VERSION").to_owned(),
                protocol: self.protocol,
                default_grants: ALL_PERMISSIONS.to_vec(),
            },
            self.registry,
            entropy,
        );
        if !self.screens.is_empty() {
            core.set_local_screens(Micros::ZERO, self.screens.clone());
        }
        let transport = Arc::new(transport);
        self.bulk.set_transport(transport.clone());
        let (input_tx, input_rx) = (self.input_tx, self.input_rx);
        let (events, _) = broadcast::channel(256);
        let (connected_tx, connected_rx) = watch::channel(HashSet::new());
        let status = Arc::new(Mutex::new(NodeStatus {
            device_id,
            name: self.name.clone(),
            listen,
            state: DeviceState::Connected,
            peers: Vec::new(),
            layout: core.layout().cloned(),
            network_profile: None,
        }));
        let license = self.license.unwrap_or_else(LicenseStore::in_memory);
        let peer_telemetry = Arc::new(Mutex::new(HashMap::new()));
        let handle = NodeHandle {
            inner: Arc::new(Inner {
                input: input_tx.clone(),
                events: events.clone(),
                connected: connected_rx,
                status: status.clone(),
                peer_telemetry: peer_telemetry.clone(),
                transport: transport.clone(),
                trust: self.trust.clone(),
                license: license.clone(),
                next_conn: Mutex::new(0),
                dials: Mutex::new(HashMap::new()),
                nearby: Mutex::new(HashMap::new()),
                discovery: self.discovery.clone(),
                listen,
                bulk: self.bulk.clone(),
                left: std::sync::atomic::AtomicBool::new(false),
                name: self.name.clone(),
                platform: self.platform,
                protocol: self.protocol,
                hide_name: std::sync::atomic::AtomicBool::new(self.hide_name),
                advertisement: Mutex::new(None),
                pending_pairings: Mutex::new(HashMap::new()),
            }),
        };
        let driver = Driver {
            core,
            start: Instant::now(),
            input: input_tx,
            conns: HashMap::new(),
            events,
            connected: connected_tx,
            status,
            peer_telemetry,
            trust: self.trust.clone(),
            license,
            machine: DeviceStateMachine::new(self.profiles),
            profiles_path: self.profiles_path,
            node: Arc::downgrade(&handle.inner),
        };
        tokio::spawn(driver.run(input_rx));
        tokio::spawn(accept_loop(handle.clone()));

        if let Some(d) = &self.discovery {
            let ad = Advertisement {
                id: device_id,
                name: (!self.hide_name).then(|| self.name.clone()),
                port: listen.port(),
                state: AdState::Connected,
            };
            if let Err(e) = d.advertise(&ad) {
                warn!("cannot announce this device: {e}");
            }
            *handle
                .inner
                .advertisement
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = Some(ad);
            tokio::spawn(discovery_loop(handle.clone(), d.subscribe()));
        }
        for peer in self.trust.all() {
            if !peer.addrs.is_empty() {
                handle.dial_addrs(peer.addrs, peer.id);
            }
        }
        Ok(handle)
    }
}

struct PendingPairEntry {
    info: IncomingPairRequest,
    decision: oneshot::Sender<bool>,
}

type DialMap = HashMap<DeviceId, (Vec<SocketAddr>, JoinHandle<()>)>;
type ConnectOutcome = (SocketAddr, Result<Arc<dyn Connection>, TransportError>);

struct Inner {
    input: mpsc::UnboundedSender<Input>,
    events: broadcast::Sender<NodeEvent>,
    connected: watch::Receiver<HashSet<DeviceId>>,
    status: Arc<Mutex<NodeStatus>>,
    peer_telemetry: Arc<Mutex<HashMap<DeviceId, bridge_ipc::PeerTelemetry>>>,
    transport: Arc<QuicTransport>,
    trust: Arc<TrustStore>,
    license: Arc<LicenseStore>,
    next_conn: Mutex<u64>,
    dials: Mutex<DialMap>,
    nearby: Mutex<HashMap<DeviceId, Discovered>>,
    discovery: Option<Arc<dyn Discovery>>,
    listen: SocketAddr,
    bulk: Arc<BulkHub>,
    /// The device left the group: no dialling, incoming connections refused.
    left: std::sync::atomic::AtomicBool,
    name: String,
    platform: Platform,
    protocol: ProtocolVersion,
    hide_name: std::sync::atomic::AtomicBool,
    advertisement: Mutex<Option<Advertisement>>,
    pending_pairings: Mutex<HashMap<DeviceId, PendingPairEntry>>,
}

/// Cheap, cloneable handle to a running node.
#[derive(Clone)]
pub struct NodeHandle {
    inner: Arc<Inner>,
}

impl NodeHandle {
    pub fn device_id(&self) -> DeviceId {
        self.inner.transport.identity().id()
    }

    pub fn listen_addr(&self) -> SocketAddr {
        self.inner.listen
    }

    pub fn status(&self) -> NodeStatus {
        self.inner
            .status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Stores or clears live fleet telemetry for a connected peer in [`NodeStatus`].
    pub fn set_peer_telemetry(&self, peer: DeviceId, telemetry: Option<bridge_ipc::PeerTelemetry>) {
        {
            let mut map = self
                .inner
                .peer_telemetry
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            match telemetry.clone() {
                Some(t) => {
                    map.insert(peer, t);
                }
                None => {
                    map.remove(&peer);
                }
            }
        }
        let mut status = self.inner.status.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(entry) = status.peers.iter_mut().find(|p| p.id == peer) {
            entry.telemetry = telemetry;
        }
    }

    pub fn trust(&self) -> &Arc<TrustStore> {
        &self.inner.trust
    }

    pub fn license(&self) -> &Arc<LicenseStore> {
        &self.inner.license
    }

    pub fn connected_count(&self) -> usize {
        self.inner.connected.borrow().len()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<NodeEvent> {
        self.inner.events.subscribe()
    }

    pub fn is_connected(&self, peer: &DeviceId) -> bool {
        self.inner.connected.borrow().contains(peer)
    }

    /// Devices currently announced on the local network (paired or not).
    pub fn nearby(&self) -> Vec<Discovered> {
        let mut v: Vec<Discovered> = self
            .inner
            .nearby
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .cloned()
            .collect();
        v.sort_by_key(|d| d.id);
        v
    }

    /// Waits until `peer` is (or is not) connected, up to `timeout`.
    pub async fn wait_connected(&self, peer: DeviceId, connected: bool, timeout: Duration) -> bool {
        let mut rx = self.inner.connected.clone();
        tokio::time::timeout(timeout, rx.wait_for(|set| set.contains(&peer) == connected))
            .await
            .is_ok_and(|r| r.is_ok())
    }

    /// Publishes an arrangement from the layout editor (checked like a peer's).
    pub fn set_layout(
        &self,
        screens: Vec<bridge_protocol::control::ScreenPlacement>,
    ) -> Result<(), String> {
        self.inner
            .input
            .send(Input::SetLayout(screens))
            .map_err(|_| "the node stopped".to_owned())
    }

    /// Pause, resume, leave the group or rejoin it (ARCHITECTURE §4.2).
    pub fn set_state(&self, cmd: StateCommand) {
        let _ = self.inner.input.send(Input::State(cmd));
    }

    /// Updates whether the mDNS advertisement includes this device's name.
    pub fn set_hide_name(&self, hide: bool) {
        self.inner
            .hide_name
            .store(hide, std::sync::atomic::Ordering::Release);
        let Some(d) = &self.inner.discovery else {
            return;
        };
        let mut ad = self
            .inner
            .advertisement
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(ad) = ad.as_mut() {
            ad.name = (!hide).then(|| self.inner.name.clone());
            if let Err(e) = d.advertise(ad) {
                debug!("cannot update the announcement: {e}");
            }
        }
    }

    /// What the network monitor sees now (`None`: no default route).
    pub fn network_seen(&self, fp: Option<NetworkFingerprint>) {
        let _ = self.inner.input.send(Input::Network(fp));
    }

    /// Re-announces addresses over mDNS + UDP broadcast and triggers immediate redial
    /// when OS interfaces / Wi-Fi / Ethernet change.
    pub fn on_network_changed(&self) {
        if let Some(d) = &self.inner.discovery {
            d.refresh_network();
        }
        if !self.is_left() {
            self.redial_all();
        }
    }

    pub fn discovery_diagnostics(&self) -> DiscoveryDiagnostics {
        self.inner
            .discovery
            .as_ref()
            .map(|d| d.diagnostics())
            .unwrap_or_default()
    }

    /// Active incoming confirmation-based pairing requests waiting for user approval.
    pub fn pending_pairing_requests(&self) -> Vec<IncomingPairRequest> {
        let mut map = self
            .inner
            .pending_pairings
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        map.retain(|_, e| !e.decision.is_closed());
        let mut list: Vec<IncomingPairRequest> = map.values().map(|e| e.info.clone()).collect();
        list.sort_by_key(|r| (r.received_at, r.device));
        list
    }

    /// Accepts a pending incoming pairing request identified by device id, prefix, or name.
    pub fn accept_pairing(&self, device: &str) -> Result<DeviceId, String> {
        self.resolve_pending_decision(device, true)
    }

    /// Declines a pending incoming pairing request identified by device id, prefix, or name.
    pub fn decline_pairing(&self, device: &str) -> Result<DeviceId, String> {
        self.resolve_pending_decision(device, false)
    }

    fn resolve_pending_decision(&self, needle: &str, accept: bool) -> Result<DeviceId, String> {
        let needle_lower = needle.trim().to_lowercase();
        let mut map = self
            .inner
            .pending_pairings
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        map.retain(|_, e| !e.decision.is_closed());

        let target_id = if let Some(id) = DeviceId::from_base32(needle.trim()) {
            map.contains_key(&id).then_some(id)
        } else {
            let matches: Vec<DeviceId> = map
                .iter()
                .filter(|(id, e)| {
                    id.to_base32().starts_with(&needle_lower)
                        || e.info.fingerprint.to_lowercase().starts_with(&needle_lower)
                        || e.info.name.to_lowercase() == needle_lower
                })
                .map(|(id, _)| *id)
                .collect();
            match matches.as_slice() {
                [one] => Some(*one),
                _ => None,
            }
        };
        let Some(id) = target_id else {
            return Err(format!("no pending pairing request matches {needle}"));
        };
        if let Some(entry) = map.remove(&id) {
            let _ = entry.decision.send(accept);
            Ok(id)
        } else {
            Err(format!("pending pairing request for {needle} expired"))
        }
    }

    pub async fn profiles(&self) -> (Vec<NetworkProfile>, Option<String>) {
        let (tx, rx) = oneshot::channel();
        let _ = self.inner.input.send(Input::Profiles(tx));
        rx.await.unwrap_or_default()
    }

    /// Remembers the current network as profile `name`.
    pub async fn save_profile(&self, name: String, auto_join: bool) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        let _ = self.inner.input.send(Input::SaveProfile {
            name,
            auto_join,
            reply: tx,
        });
        rx.await.unwrap_or_else(|_| Err("the node stopped".into()))
    }

    pub async fn forget_profile(&self, name: String) -> bool {
        let (tx, rx) = oneshot::channel();
        let _ = self
            .inner
            .input
            .send(Input::ForgetProfile { name, reply: tx });
        rx.await.unwrap_or(false)
    }

    fn is_left(&self) -> bool {
        self.inner.left.load(std::sync::atomic::Ordering::Acquire)
    }

    fn announce(&self, state: AdState) {
        let Some(d) = &self.inner.discovery else {
            return;
        };
        let mut ad = self
            .inner
            .advertisement
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(ad) = ad.as_mut() {
            ad.state = state;
            if let Err(e) = d.advertise(ad) {
                debug!("cannot update the announcement: {e}");
            }
        }
    }

    /// Dials every paired device again (after rejoining the group or network change).
    fn redial_all(&self) {
        let known: HashMap<DeviceId, Vec<SocketAddr>> = {
            let dials = self.inner.dials.lock().unwrap_or_else(|p| p.into_inner());
            dials.iter().map(|(p, (a, _))| (*p, a.clone())).collect()
        };
        for peer in self.inner.trust.all() {
            let mut addrs = Vec::new();
            if let Some(live) = known.get(&peer.id) {
                addrs.extend_from_slice(live);
            }
            addrs.extend_from_slice(&peer.addrs);
            if !addrs.is_empty() {
                self.dial_addrs(addrs, peer.id);
            }
        }
    }

    /// Keeps a connection to `peer` at `addr`, redialling with backoff while it is lost.
    /// A second call for the same peer replaces the address.
    pub fn dial(&self, addr: SocketAddr, peer: DeviceId) {
        self.dial_addrs(vec![addr], peer);
    }

    /// Keeps a connection to `peer` using Happy Eyeballs parallel racing over all `addrs`.
    pub fn dial_addrs(&self, addrs: Vec<SocketAddr>, peer: DeviceId) {
        let ordered = sort_and_filter_peer_addrs(addrs);
        if ordered.is_empty() {
            return;
        }
        let mut dials = self.inner.dials.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((old, task)) = dials.get(&peer) {
            if *old == ordered && !task.is_finished() {
                return;
            }
            task.abort();
        }
        let task = tokio::spawn(dial_loop(self.clone(), ordered.clone(), peer));
        dials.insert(peer, (ordered, task));
    }

    fn stop_dial(&self, peer: &DeviceId) {
        if let Some((_, task)) = self
            .inner
            .dials
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(peer)
        {
            task.abort();
        }
    }

    /// Forgets `peer`: removes it from the trust store, tells it, closes connections.
    pub fn unpair(&self, peer: DeviceId) -> bool {
        self.stop_dial(&peer);
        let known = self.inner.trust.remove(&peer);
        let _ = self.inner.input.send(Input::Revoke(peer));
        known
    }

    pub fn set_permissions(&self, peer: DeviceId, granted: Vec<PermissionId>) -> bool {
        let g = granted.clone();
        let known = self.inner.trust.update(&peer, |p| p.granted = g);
        if known {
            let _ = self.inner.input.send(Input::SetGrants(peer, granted));
        }
        known
    }

    /// Opens the pairing window and returns what to show: the code and the QR URI.
    pub async fn open_pairing(&self) -> Result<PairingInvite, NodeError> {
        let (tx, rx) = oneshot::channel();
        self.inner
            .input
            .send(Input::OpenPairing(tx))
            .map_err(|_| NodeError::Stopped)?;
        let (code, qr, expires_in) = rx
            .await
            .map_err(|_| NodeError::Stopped)?
            .map_err(NodeError::Pairing)?;
        Ok(PairingInvite::new(
            self.device_id(),
            &self.advertised_addrs(),
            &code,
            &qr,
            expires_in,
        ))
    }

    pub fn close_pairing(&self) {
        let _ = self.inner.input.send(Input::ClosePairing);
        let pending = std::mem::take(
            &mut *self
                .inner
                .pending_pairings
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        );
        for (_, entry) in pending {
            let _ = entry.decision.send(false);
        }
    }

    /// The local monitors changed (resolution, hot-plug).
    pub fn set_screens(&self, screens: Vec<bridge_core::LocalScreen>) {
        let _ = self.inner.input.send(Input::SetScreens(screens));
    }

    /// The current shared screen layout.
    pub fn layout(&self) -> Option<bridge_protocol::control::LayoutUpdate> {
        self.inner
            .status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .layout
            .clone()
    }

    /// All physical LAN IPv4 addresses peers should dial, in priority order.
    /// Excludes VPN tunnels, virtual adapters, link-local, and loopback.
    pub fn advertised_addrs(&self) -> Vec<SocketAddr> {
        let listen = self.inner.listen;
        if !listen.ip().is_unspecified() {
            return vec![listen];
        }
        let port = listen.port();
        let lan_ips = local_lan_ipv4s();
        if !lan_ips.is_empty() {
            return lan_ips
                .into_iter()
                .map(|ip| SocketAddr::new(std::net::IpAddr::V4(ip), port))
                .collect();
        }
        // Fallback when no physical LAN interface was detected (e.g. minimal container).
        let fallback = std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|s| s.connect("192.0.2.1:9").and_then(|_| s.local_addr()))
            .map(|a| SocketAddr::new(a.ip(), port))
            .unwrap_or(listen);
        vec![fallback]
    }

    /// Pairs with the device at `addr` using a code or QR secret; on success the device
    /// is trusted and kept connected. Returns its id.
    pub async fn pair(
        &self,
        addr: SocketAddr,
        expect: ExpectedPeer,
        secret: PairingSecret,
    ) -> Result<DeviceId, NodeError> {
        self.pair_addrs(&[addr], expect, secret).await
    }

    /// Pairs with a device using Happy Eyeballs parallel racing across all candidate `addrs`.
    pub async fn pair_addrs(
        &self,
        addrs: &[SocketAddr],
        expect: ExpectedPeer,
        secret: PairingSecret,
    ) -> Result<DeviceId, NodeError> {
        let ordered = sort_and_filter_peer_addrs(addrs.iter().copied());
        let candidates = if ordered.is_empty() {
            addrs.to_vec()
        } else {
            ordered
        };
        if candidates.is_empty() {
            return Err(NodeError::Pairing("no reachable peer address".into()));
        }
        let mut events = self.subscribe();
        let (winning_addr, conn) = happy_eyeballs_connect(
            &self.inner.transport,
            &candidates,
            expect,
            bridge_core::ConnectionKind::Interactive,
        )
        .await?;
        let peer = conn.peer();
        let (conn_id, mut closed) = self.attach(conn, Role::Initiator, Some(secret)).await?;
        let outcome = tokio::time::timeout(PAIR_TIMEOUT, async {
            let mut paired: Option<DeviceId> = None;
            loop {
                let ev = tokio::select! {
                    ev = events.recv() => ev,
                    info = &mut closed => {
                        let why = info.map(|i| i.reason).unwrap_or_default();
                        return Err(if why.is_empty() { "the connection closed".to_owned() } else { why });
                    }
                };
                match ev {
                    Ok(NodeEvent::Core(CoreEvent::Paired { conn, peer, .. })) if conn == conn_id => {
                        if self.is_connected(&peer) {
                            return Ok(peer);
                        }
                        paired = Some(peer);
                    }
                    Ok(NodeEvent::Core(CoreEvent::PeerUp(p))) if paired == Some(p.id) => {
                        return Ok(p.id);
                    }
                    Ok(NodeEvent::Core(CoreEvent::PairingFailed { conn, reason, .. })) if conn == conn_id => {
                        return Err(reason);
                    }
                    Ok(NodeEvent::Core(CoreEvent::Rejected { conn, message, .. })) if conn == conn_id => {
                        return Err(message);
                    }
                    Err(broadcast::error::RecvError::Closed) => return Err("the node stopped".to_owned()),
                    _ => {}
                }
            }
        })
        .await
        .map_err(|_| NodeError::Pairing("pairing timed out".into()))?;
        let paired = outcome.map_err(NodeError::Pairing)?;
        debug_assert_eq!(paired, peer);
        let mut dial_list = vec![winning_addr];
        for a in candidates {
            if !dial_list.contains(&a) {
                dial_list.push(a);
            }
        }
        self.dial_addrs(dial_list, paired);
        Ok(paired)
    }

    /// Initiates confirmation-based pairing without a 6-digit code: the responder must
    /// have its pairing window open and explicitly accept after comparing the 8-char SAS.
    pub async fn request_pairing(
        &self,
        addrs: &[SocketAddr],
        expect: ExpectedPeer,
    ) -> Result<DeviceId, NodeError> {
        let ordered = sort_and_filter_peer_addrs(addrs.iter().copied());
        let candidates = if ordered.is_empty() {
            addrs.to_vec()
        } else {
            ordered
        };
        if candidates.is_empty() {
            return Err(NodeError::Pairing("no reachable peer address".into()));
        }
        let (winning_addr, conn) = happy_eyeballs_connect(
            &self.inner.transport,
            &candidates,
            expect,
            bridge_core::ConnectionKind::Interactive,
        )
        .await
        .map_err(|e| match e {
            TransportError::NotPaired => {
                NodeError::Pairing("the other device is not accepting pairing requests".into())
            }
            other => NodeError::Transport(other),
        })?;
        let peer = conn.peer();
        let (mut send, mut recv) = conn.open_bi(100).await?;
        send.write_all(&[ChannelClass::Control.stream_tag()])
            .await?;

        let hello = ClientHello {
            protocol: self.inner.protocol,
            app_version: BoundedString::truncating(env!("CARGO_PKG_VERSION")),
            device_id: self.device_id(),
            name: BoundedString::truncating(&self.inner.name),
            platform: self.inner.platform,
            features: BoundedVec::new(),
            intent: Intent::Normal,
            resume: None,
        };
        send_control_frame(&mut send, hello.into()).await?;

        let mut decoder = FrameDecoder::new(ChannelClass::Control.max_frame_len());
        let frame = match read_one_frame(&mut recv, &mut decoder, PAIR_APPROVAL_TIMEOUT).await {
            Ok(f) => f,
            Err(e) => {
                conn.close(CloseCode::PAIRING_FAILED, "approval timeout");
                return Err(NodeError::Pairing(e));
            }
        };
        let env = Envelope::parse(&frame)
            .map_err(|e| NodeError::Pairing(format!("bad pairing reply: {e}")))?;
        let msg = ControlMessage::from_envelope(&env)
            .map_err(|e| NodeError::Pairing(format!("bad pairing reply: {e}")))?;

        match msg {
            ControlMessage::ServerHello(sh) => {
                if sh.device_id != peer {
                    conn.close(CloseCode::PROTOCOL_VIOLATION, "mismatched identity");
                    return Err(NodeError::Pairing(
                        "peer identity does not match certificate".into(),
                    ));
                }
                if check_compatibility(self.inner.protocol, sh.protocol).is_err() {
                    conn.close(CloseCode::INCOMPATIBLE_VERSION, "incompatible protocol");
                    return Err(NodeError::Pairing("incompatible protocol version".into()));
                }
                let mut trusted = TrustedPeer::own_device(peer);
                trusted.name = Some(sh.name.to_string());
                trusted.addrs = vec![winning_addr];
                self.inner.trust.insert(trusted);
                conn.close(CloseCode::NORMAL, "pairing approved");

                let mut dial_list = vec![winning_addr];
                for a in candidates {
                    if !dial_list.contains(&a) {
                        dial_list.push(a);
                    }
                }
                self.dial_addrs(dial_list, peer);
                if !self
                    .wait_connected(peer, true, Duration::from_secs(10))
                    .await
                {
                    return Err(NodeError::Pairing(
                        "paired, but failed to establish session".into(),
                    ));
                }
                Ok(peer)
            }
            ControlMessage::Reject(r) => {
                conn.close(r.code, "rejected");
                Err(NodeError::Pairing(r.message.to_string()))
            }
            _ => {
                conn.close(CloseCode::PROTOCOL_VIOLATION, "unexpected pairing reply");
                Err(NodeError::Pairing("unexpected reply from peer".into()))
            }
        }
    }

    pub async fn shutdown(&self) {
        if let Some(d) = &self.inner.discovery {
            d.withdraw();
        }
        for (_, (_, task)) in self
            .inner
            .dials
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .drain()
        {
            task.abort();
        }
        let (tx, rx) = oneshot::channel();
        if self.inner.input.send(Input::Shutdown(tx)).is_ok() {
            let _ = rx.await;
        }
        self.inner.transport.close();
    }

    fn next_conn(&self) -> ConnId {
        let mut n = self
            .inner
            .next_conn
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *n += 1;
        ConnId(*n)
    }

    /// Opens or accepts the control stream and hands the connection to the driver.
    async fn attach(
        &self,
        conn: Arc<dyn Connection>,
        role: Role,
        pair: Option<PairingSecret>,
    ) -> Result<(ConnId, oneshot::Receiver<CloseInfo>), TransportError> {
        let PeerAddr::Ip(remote) = conn.remote();
        self.inner.bulk.note_peer(conn.peer(), remote);
        let priority = 100;
        let (mut send, mut recv) = match role {
            Role::Initiator => {
                let (mut s, r) = conn.open_bi(priority).await?;
                s.write_all(&[ChannelClass::Control.stream_tag()]).await?;
                (s, r)
            }
            Role::Responder => {
                let (s, mut r) = conn.accept_bi().await?;
                let mut tag = [0u8; 1];
                read_exact(&mut r, &mut tag).await?;
                if tag[0] != ChannelClass::Control.stream_tag() {
                    conn.close(
                        CloseCode::PROTOCOL_VIOLATION,
                        "first stream must be control",
                    );
                    return Err(TransportError::Other("bad control stream".into()));
                }
                (s, r)
            }
        };
        let id = self.next_conn();
        let (closed_tx, closed_rx) = oneshot::channel();
        let input = self.inner.input.clone();
        let (writer, writer_rx) = mpsc::unbounded_channel::<WriterMsg>();
        tokio::spawn(async move { write_frames(&mut *send, writer_rx).await });
        let input2 = input.clone();
        tokio::spawn(
            async move { read_frames(id, ChannelClass::Control, &mut *recv, input2).await },
        );
        input
            .send(Input::Connected {
                id,
                conn,
                role,
                control: writer,
                closed: closed_tx,
                pair,
            })
            .map_err(|_| TransportError::Other("node stopped".into()))?;
        Ok((id, closed_rx))
    }

    async fn attach_with_buffered_control(
        &self,
        conn: Arc<dyn Connection>,
        mut send: Box<dyn SendStream>,
        mut recv: Box<dyn RecvStream>,
        first_frame: Vec<u8>,
        decoder: FrameDecoder,
    ) -> Result<(ConnId, oneshot::Receiver<CloseInfo>), TransportError> {
        let PeerAddr::Ip(remote) = conn.remote();
        self.inner.bulk.note_peer(conn.peer(), remote);
        let id = self.next_conn();
        let (closed_tx, closed_rx) = oneshot::channel();
        let input = self.inner.input.clone();
        let (writer, writer_rx) = mpsc::unbounded_channel::<WriterMsg>();
        tokio::spawn(async move { write_frames(&mut *send, writer_rx).await });
        input
            .send(Input::Connected {
                id,
                conn,
                role: Role::Responder,
                control: writer,
                closed: closed_tx,
                pair: None,
            })
            .map_err(|_| TransportError::Other("node stopped".into()))?;
        input
            .send(Input::Frame {
                conn: id,
                channel: ChannelClass::Control,
                bytes: first_frame,
            })
            .map_err(|_| TransportError::Other("node stopped".into()))?;
        let input2 = input.clone();
        tokio::spawn(async move {
            read_frames_with_decoder(id, ChannelClass::Control, &mut *recv, input2, decoder).await
        });
        Ok((id, closed_rx))
    }
}

async fn send_control_frame(
    send: &mut Box<dyn SendStream>,
    msg: ControlMessage,
) -> Result<(), TransportError> {
    let env = msg
        .to_envelope()
        .map_err(|e| TransportError::Other(e.to_string()))?
        .to_bytes();
    let mut frame = Vec::with_capacity(env.len() + 5);
    encode_frame(&env, ChannelClass::Control.max_frame_len(), &mut frame)
        .map_err(|e| TransportError::Other(e.to_string()))?;
    send.write_all(&frame).await
}

async fn read_one_frame(
    recv: &mut Box<dyn RecvStream>,
    decoder: &mut FrameDecoder,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    tokio::time::timeout(timeout, async {
        let mut buf = vec![0u8; 4096];
        loop {
            match decoder.next_frame() {
                Ok(Some(frame)) => return Ok(frame),
                Ok(None) => {}
                Err(e) => return Err(format!("malformed frame: {e}")),
            }
            match recv.read(&mut buf).await {
                Ok(Some(n)) => decoder.push(&buf[..n]),
                Ok(None) => return Err("the connection closed".into()),
                Err(e) => return Err(e.to_string()),
            }
        }
    })
    .await
    .map_err(|_| "pairing timed out".to_owned())?
}

async fn handle_incoming_unpaired(node: NodeHandle, conn: Arc<dyn Connection>) {
    let peer = conn.peer();
    let PeerAddr::Ip(remote) = conn.remote();
    let Ok(Ok((mut send, mut recv))) =
        tokio::time::timeout(Duration::from_secs(5), conn.accept_bi()).await
    else {
        conn.close(CloseCode::PROTOCOL_VIOLATION, "control stream timeout");
        return;
    };
    let mut tag = [0u8; 1];
    if tokio::time::timeout(Duration::from_secs(5), read_exact(&mut recv, &mut tag))
        .await
        .is_err_and(|_| true)
        || tag[0] != ChannelClass::Control.stream_tag()
    {
        conn.close(
            CloseCode::PROTOCOL_VIOLATION,
            "first stream must be control",
        );
        return;
    }

    let mut decoder = FrameDecoder::new(ChannelClass::Control.max_frame_len());
    let Ok(first_frame) = read_one_frame(&mut recv, &mut decoder, Duration::from_secs(5)).await
    else {
        conn.close(CloseCode::PROTOCOL_VIOLATION, "missing client hello");
        return;
    };
    let Ok(env) = Envelope::parse(&first_frame) else {
        conn.close(CloseCode::PROTOCOL_VIOLATION, "bad envelope");
        return;
    };
    let Ok(ControlMessage::ClientHello(hello)) = ControlMessage::from_envelope(&env) else {
        conn.close(CloseCode::PROTOCOL_VIOLATION, "expected client hello");
        return;
    };

    if hello.intent == Intent::Pair {
        // Standard SPAKE2 6-digit code or QR flow: hand directly to Core.
        if let Err(e) = node
            .attach_with_buffered_control(conn, send, recv, first_frame, decoder)
            .await
        {
            debug!(%peer, "incoming SPAKE2 pairing attach failed: {e}");
        }
        return;
    }

    // Confirmation-based pairing without code: requires an open pairing window.
    if hello.device_id != peer {
        conn.close(CloseCode::PROTOCOL_VIOLATION, "identity mismatch");
        return;
    }
    if check_compatibility(node.inner.protocol, hello.protocol).is_err() {
        let _ = send_control_frame(
            &mut send,
            Reject {
                code: CloseCode::INCOMPATIBLE_VERSION,
                protocol: node.inner.protocol,
                message: BoundedString::truncating("incompatible protocol version"),
            }
            .into(),
        )
        .await;
        let _ = send.finish();
        tokio::time::sleep(Duration::from_millis(50)).await;
        conn.close(CloseCode::INCOMPATIBLE_VERSION, "incompatible protocol");
        return;
    }
    if !node.inner.trust.pairing_open() {
        let _ = send_control_frame(
            &mut send,
            Reject {
                code: CloseCode::NOT_PAIRED,
                protocol: node.inner.protocol,
                message: BoundedString::truncating("this device is not paired"),
            }
            .into(),
        )
        .await;
        let _ = send.finish();
        tokio::time::sleep(Duration::from_millis(50)).await;
        conn.close(CloseCode::NOT_PAIRED, "not paired");
        return;
    }

    let (decision_tx, decision_rx) = oneshot::channel::<bool>();
    let req = IncomingPairRequest {
        device: peer,
        fingerprint: peer.fingerprint(),
        sas: derive_pairing_sas(node.device_id(), peer),
        name: hello.name.to_string(),
        platform: platform_label(hello.platform),
        addr: Some(remote.to_string()),
        received_at: unix_now(),
        expires_secs: PAIR_APPROVAL_TIMEOUT.as_secs(),
    };
    let queued = {
        let mut pending = node
            .inner
            .pending_pairings
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        pending.retain(|_, e| !e.decision.is_closed());
        if pending.len() >= MAX_PENDING_PAIRINGS && !pending.contains_key(&peer) {
            false
        } else {
            pending.insert(
                peer,
                PendingPairEntry {
                    info: req.clone(),
                    decision: decision_tx,
                },
            );
            true
        }
    };
    if !queued {
        let _ = send_control_frame(
            &mut send,
            Reject {
                code: CloseCode::PAIRING_FAILED,
                protocol: node.inner.protocol,
                message: BoundedString::truncating("too many pending pairing requests"),
            }
            .into(),
        )
        .await;
        let _ = send.finish();
        tokio::time::sleep(Duration::from_millis(50)).await;
        conn.close(CloseCode::PAIRING_FAILED, "too many pending requests");
        return;
    }
    let _ = node
        .inner
        .events
        .send(NodeEvent::IncomingPairingRequest(req));

    let approved = tokio::select! {
        res = decision_rx => res.unwrap_or(false),
        _ = conn.closed() => {
            node.inner
                .pending_pairings
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(&peer);
            return;
        }
        _ = tokio::time::sleep(PAIR_APPROVAL_TIMEOUT) => {
            node.inner
                .pending_pairings
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .remove(&peer);
            false
        }
    };

    if approved {
        let mut trusted = TrustedPeer::own_device(peer);
        trusted.name = Some(hello.name.to_string());
        trusted.addrs = vec![remote];
        node.inner.trust.insert(trusted);
        node.close_pairing();

        let reply = ServerHello {
            protocol: node.inner.protocol,
            app_version: BoundedString::truncating(env!("CARGO_PKG_VERSION")),
            device_id: node.device_id(),
            name: BoundedString::truncating(&node.inner.name),
            platform: node.inner.platform,
            features: BoundedVec::new(),
            negotiated: BoundedVec::new(),
            session: SessionToken([0; 16]),
        };
        let _ = send_control_frame(&mut send, reply.into()).await;
        let _ = send.finish();
        let _ = tokio::time::timeout(Duration::from_millis(500), conn.closed()).await;
        conn.close(CloseCode::NORMAL, "pairing approved");
    } else {
        let _ = send_control_frame(
            &mut send,
            Reject {
                code: CloseCode::PAIRING_FAILED,
                protocol: node.inner.protocol,
                message: BoundedString::truncating("pairing declined"),
            }
            .into(),
        )
        .await;
        let _ = send.finish();
        tokio::time::sleep(Duration::from_millis(50)).await;
        conn.close(CloseCode::PAIRING_FAILED, "pairing declined");
    }
}

async fn accept_loop(node: NodeHandle) {
    while let Some(result) = node.inner.transport.accept().await {
        match result {
            Ok(conn) if node.is_left() => {
                conn.close(CloseCode::LEAVING, "this device left the group");
            }
            Ok(conn) if conn.kind() == bridge_core::ConnectionKind::Bulk => {
                if node.inner.trust.is_trusted(&conn.peer()) {
                    tokio::spawn(node.inner.bulk.clone().serve(conn));
                } else {
                    conn.close(
                        CloseCode::NOT_PAIRED,
                        "bulk connections require a paired device",
                    );
                }
            }
            Ok(conn) => {
                let node = node.clone();
                tokio::spawn(async move {
                    let peer = conn.peer();
                    if node.inner.trust.is_trusted(&peer) {
                        if let Err(e) = node.attach(conn, Role::Responder, None).await {
                            debug!(%peer, "incoming connection failed: {e}");
                        }
                    } else {
                        handle_incoming_unpaired(node, conn).await;
                    }
                });
            }
            Err(e) => debug!("incoming handshake failed: {e}"),
        }
    }
}

async fn discovery_loop(node: NodeHandle, mut events: mpsc::UnboundedReceiver<DiscoveryEvent>) {
    while let Some(ev) = events.recv().await {
        let ev = match ev {
            DiscoveryEvent::Found(mut d) => {
                let sorted = sort_and_filter_peer_addrs(d.addrs.iter().copied());
                if !sorted.is_empty() {
                    d.addrs = sorted;
                }
                node.inner
                    .nearby
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .insert(d.id, d.clone());
                if let Some(trusted) = node.inner.trust.get(&d.id) {
                    if node.inner.trust.note_discovered_addrs(&d.id, &d.addrs) {
                        info!(peer = %d.id.fingerprint(), addrs = ?d.addrs, "updated trusted peer DHCP address from discovery");
                    }
                    if d.state != AdState::Left && !d.addrs.is_empty() {
                        let mut merged = d.addrs.clone();
                        for old in trusted.addrs {
                            if !merged.contains(&old) {
                                merged.push(old);
                            }
                        }
                        node.dial_addrs(merged, d.id);
                    }
                }
                DiscoveryEvent::Found(d)
            }
            DiscoveryEvent::Lost(id) => {
                node.inner
                    .nearby
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(&id);
                DiscoveryEvent::Lost(id)
            }
        };
        let _ = node.inner.events.send(NodeEvent::Nearby(ev));
    }
}

fn error_rank(err: &TransportError) -> u8 {
    match err {
        TransportError::NotPaired | TransportError::WrongPeer => 3,
        TransportError::BadIdentity(_) | TransportError::Tls(_) => 2,
        TransportError::Closed(_) | TransportError::Other(_) => 1,
        TransportError::TimedOut | TransportError::Io(_) => 0,
    }
}

/// RFC 8305-style staggered parallel connection racing across all candidate addresses.
async fn happy_eyeballs_connect(
    transport: &Arc<QuicTransport>,
    addrs: &[SocketAddr],
    expect: ExpectedPeer,
    kind: bridge_core::ConnectionKind,
) -> Result<(SocketAddr, Arc<dyn Connection>), TransportError> {
    if addrs.is_empty() {
        return Err(TransportError::Other("no peer addresses".into()));
    }
    if addrs.len() == 1 {
        let addr = addrs[0];
        let conn = tokio::time::timeout(
            CONNECT_ATTEMPT_TIMEOUT,
            transport.connect(PeerAddr::Ip(addr), expect, kind),
        )
        .await
        .map_err(|_| TransportError::TimedOut)??;
        return Ok((addr, conn));
    }

    let mut set: JoinSet<ConnectOutcome> = JoinSet::new();
    let spawn_one = |set: &mut JoinSet<_>, addr: SocketAddr| {
        let t = transport.clone();
        set.spawn(async move {
            let res = match tokio::time::timeout(
                CONNECT_ATTEMPT_TIMEOUT,
                t.connect(PeerAddr::Ip(addr), expect, kind),
            )
            .await
            {
                Ok(r) => r,
                Err(_) => Err(TransportError::TimedOut),
            };
            (addr, res)
        });
    };

    spawn_one(&mut set, addrs[0]);
    let mut next_idx = 1usize;
    let mut best_err: Option<TransportError> = None;

    while next_idx < addrs.len() || !set.is_empty() {
        if next_idx < addrs.len() {
            tokio::select! {
                res = set.join_next() => {
                    match res {
                        Some(Ok((addr, Ok(conn)))) => {
                            set.abort_all();
                            return Ok((addr, conn));
                        }
                        Some(Ok((_, Err(e)))) => {
                            if best_err.as_ref().is_none_or(|b| error_rank(&e) > error_rank(b)) {
                                best_err = Some(e);
                            }
                            spawn_one(&mut set, addrs[next_idx]);
                            next_idx += 1;
                        }
                        Some(Err(_)) | None => {
                            spawn_one(&mut set, addrs[next_idx]);
                            next_idx += 1;
                        }
                    }
                }
                _ = tokio::time::sleep(HAPPY_EYEBALLS_STAGGER) => {
                    spawn_one(&mut set, addrs[next_idx]);
                    next_idx += 1;
                }
            }
        } else {
            let Some(res) = set.join_next().await else {
                break;
            };
            match res {
                Ok((addr, Ok(conn))) => {
                    set.abort_all();
                    return Ok((addr, conn));
                }
                Ok((_, Err(e))) => {
                    if best_err
                        .as_ref()
                        .is_none_or(|b| error_rank(&e) > error_rank(b))
                    {
                        best_err = Some(e);
                    }
                }
                Err(_) => {}
            }
        }
    }

    Err(best_err.unwrap_or(TransportError::TimedOut))
}

async fn dial_loop(node: NodeHandle, addrs: Vec<SocketAddr>, peer: DeviceId) {
    let mut backoff = Duration::from_millis(250);
    let mut limit_warned = false;
    let primary_addr = addrs[0];
    loop {
        // Never race a connection the peer already has with us.
        let mut connected = node.inner.connected.clone();
        if connected
            .wait_for(|set| !set.contains(&peer))
            .await
            .is_err()
        {
            return;
        }
        if node.inner.input.is_closed() || node.is_left() {
            return;
        }
        if !node
            .inner
            .license
            .allows_peer_count(node.connected_count() + 1)
        {
            if !limit_warned {
                warn!(%peer, "{FREE_DEVICE_LIMIT_MSG}");
                limit_warned = true;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        }
        limit_warned = false;
        let started = Instant::now();
        // If the peer connects to us while an earlier dial attempt is still in flight
        // (e.g. retrying QUIC Initial packets after a transient outage), abort the
        // redundant dial immediately instead of replacing a live, healthy session.
        let result = tokio::select! {
            res = happy_eyeballs_connect(
                &node.inner.transport,
                &addrs,
                ExpectedPeer::Device(peer),
                bridge_core::ConnectionKind::Interactive,
            ) => res,
            changed = connected.wait_for(|set| set.contains(&peer)) => {
                if changed.is_ok() {
                    debug!(%peer, "cancelling in-flight dial: peer already connected");
                    backoff = Duration::from_millis(250);
                    continue;
                }
                return;
            }
        };
        if node.is_connected(&peer) {
            if let Ok((_, conn)) = result {
                conn.close(CloseCode::NORMAL, "already connected");
            }
            backoff = Duration::from_millis(250);
            continue;
        }
        let (last_addr, stop) = match result {
            Ok((addr, conn)) => match node.attach(conn, Role::Initiator, None).await {
                Ok((_, closed)) => match closed.await {
                    Ok(info) => (addr, permanent(&info)),
                    Err(_) => return,
                },
                Err(e) => {
                    debug!(%addr, "attach failed: {e}");
                    (addr, None)
                }
            },
            Err(TransportError::NotPaired) => (
                primary_addr,
                Some("the peer does not trust this device".to_owned()),
            ),
            Err(TransportError::WrongPeer) => (
                primary_addr,
                Some("another device answered at this address".to_owned()),
            ),
            Err(e) => {
                debug!(?addrs, "dial failed: {e}");
                (primary_addr, None)
            }
        };
        if let Some(reason) = stop {
            info!(addr = %last_addr, %peer, "giving up: {reason}");
            let _ = node.inner.events.send(NodeEvent::DialStopped {
                addr: last_addr,
                peer,
                reason,
            });
            return;
        }
        if started.elapsed() > STABLE_CONNECTION {
            backoff = Duration::from_millis(250);
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

fn permanent(info: &CloseInfo) -> Option<String> {
    match info.code {
        Some(CloseCode::NOT_PAIRED) => Some("the peer does not trust this device".into()),
        Some(CloseCode::REVOKED) => Some("the pairing was revoked".into()),
        // It dials us when it rejoins (or mDNS announces it again).
        Some(CloseCode::LEAVING) => Some("the device left the group".into()),
        Some(CloseCode::INCOMPATIBLE_VERSION) => {
            Some(format!("incompatible version: {}", info.reason))
        }
        _ => None,
    }
}

async fn read_exact(r: &mut Box<dyn RecvStream>, buf: &mut [u8]) -> Result<(), TransportError> {
    let mut got = 0;
    while got < buf.len() {
        match r.read(&mut buf[got..]).await? {
            Some(n) => got += n,
            None => return Err(TransportError::Other("stream ended early".into())),
        }
    }
    Ok(())
}

enum WriterMsg {
    Frame(Vec<u8>),
    /// Close the connection after everything queued before it has been written:
    /// closing a QUIC connection discards unsent stream data, and a `Reject` or
    /// `Unpaired` right before the close must reach the peer.
    CloseAfter {
        conn: Arc<dyn Connection>,
        code: CloseCode,
        reason: String,
    },
}

const CLOSE_FLUSH_LIMIT: Duration = Duration::from_millis(500);

async fn write_frames(send: &mut dyn SendStream, mut rx: mpsc::UnboundedReceiver<WriterMsg>) {
    while let Some(msg) = rx.recv().await {
        match msg {
            WriterMsg::Frame(frame) => {
                if send.write_all(&frame).await.is_err() {
                    return;
                }
            }
            WriterMsg::CloseAfter { conn, code, reason } => {
                let _ = send.finish();
                // Give the peer a moment to acknowledge the last frames.
                let _ = tokio::time::timeout(CLOSE_FLUSH_LIMIT, async {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                })
                .await;
                conn.close(code, &reason);
                return;
            }
        }
    }
    let _ = send.finish();
}

async fn read_frames(
    conn: ConnId,
    channel: ChannelClass,
    recv: &mut dyn RecvStream,
    input: mpsc::UnboundedSender<Input>,
) {
    read_frames_with_decoder(
        conn,
        channel,
        recv,
        input,
        FrameDecoder::new(channel.max_frame_len()),
    )
    .await;
}

async fn read_frames_with_decoder(
    conn: ConnId,
    channel: ChannelClass,
    recv: &mut dyn RecvStream,
    input: mpsc::UnboundedSender<Input>,
    mut decoder: FrameDecoder,
) {
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        loop {
            match decoder.next_frame() {
                Ok(Some(frame)) => {
                    if input
                        .send(Input::Frame {
                            conn,
                            channel,
                            bytes: frame,
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = input.send(Input::Violation {
                        conn,
                        reason: e.to_string(),
                    });
                    return;
                }
            }
        }
        match recv.read(&mut buf).await {
            Ok(Some(n)) => decoder.push(&buf[..n]),
            Ok(None) | Err(_) => return,
        }
    }
}

async fn accept_streams(
    conn_id: ConnId,
    conn: Arc<dyn Connection>,
    input: mpsc::UnboundedSender<Input>,
) {
    while let Ok(mut recv) = conn.accept_uni().await {
        let input = input.clone();
        tokio::spawn(async move {
            let mut tag = [0u8; 1];
            if read_exact(&mut recv, &mut tag).await.is_err() {
                return;
            }
            match ChannelClass::from_stream_tag(tag[0]) {
                Some(class) if class != ChannelClass::Control => {
                    read_frames(conn_id, class, &mut *recv, input).await;
                }
                _ => {
                    let reason = format!("unexpected stream tag {}", tag[0]);
                    let _ = input.send(Input::Violation {
                        conn: conn_id,
                        reason,
                    });
                }
            }
        });
    }
}

async fn read_datagrams(
    conn_id: ConnId,
    conn: Arc<dyn Connection>,
    input: mpsc::UnboundedSender<Input>,
) {
    let limit = ChannelClass::InputMotion.max_frame_len() as usize;
    while let Ok(d) = conn.recv_datagram().await {
        if d.len() > limit {
            continue;
        }
        if input
            .send(Input::Datagram {
                conn: conn_id,
                bytes: d,
            })
            .is_err()
        {
            return;
        }
    }
}

type PairingReply = Result<(PairingSecret, PairingSecret, Duration), String>;

enum Input {
    Connected {
        id: ConnId,
        conn: Arc<dyn Connection>,
        role: Role,
        control: mpsc::UnboundedSender<WriterMsg>,
        closed: oneshot::Sender<CloseInfo>,
        pair: Option<PairingSecret>,
    },
    Frame {
        conn: ConnId,
        channel: ChannelClass,
        bytes: Vec<u8>,
    },
    Datagram {
        conn: ConnId,
        bytes: Bytes,
    },
    Violation {
        conn: ConnId,
        reason: String,
    },
    Closed {
        conn: ConnId,
        info: CloseInfo,
    },
    Revoke(DeviceId),
    SetGrants(DeviceId, Vec<PermissionId>),
    OpenPairing(oneshot::Sender<PairingReply>),
    ClosePairing,
    Local {
        feature: bridge_protocol::FeatureId,
        event: Box<dyn std::any::Any + Send>,
    },
    SetScreens(Vec<bridge_core::LocalScreen>),
    State(StateCommand),
    SetLayout(Vec<bridge_protocol::control::ScreenPlacement>),
    Network(Option<NetworkFingerprint>),
    Profiles(oneshot::Sender<(Vec<NetworkProfile>, Option<String>)>),
    SaveProfile {
        name: String,
        auto_join: bool,
        reply: oneshot::Sender<Result<(), String>>,
    },
    ForgetProfile {
        name: String,
        reply: oneshot::Sender<bool>,
    },
    Shutdown(oneshot::Sender<()>),
}

struct ConnEntry {
    conn: Arc<dyn Connection>,
    writers: HashMap<ChannelClass, mpsc::UnboundedSender<WriterMsg>>,
    closed: Option<oneshot::Sender<CloseInfo>>,
}

struct Driver {
    core: Core,
    start: Instant,
    input: mpsc::UnboundedSender<Input>,
    conns: HashMap<ConnId, ConnEntry>,
    events: broadcast::Sender<NodeEvent>,
    connected: watch::Sender<HashSet<DeviceId>>,
    status: Arc<Mutex<NodeStatus>>,
    peer_telemetry: Arc<Mutex<HashMap<DeviceId, bridge_ipc::PeerTelemetry>>>,
    trust: Arc<TrustStore>,
    license: Arc<LicenseStore>,
    machine: DeviceStateMachine,
    profiles_path: Option<std::path::PathBuf>,
    node: std::sync::Weak<Inner>,
}

impl Driver {
    fn now(&self) -> Micros {
        Micros::from_duration(self.start.elapsed())
    }

    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Input>) {
        loop {
            let deadline = self
                .core
                .next_deadline()
                .map(|d| self.start + d.as_duration())
                .unwrap_or_else(|| Instant::now() + Duration::from_millis(250))
                .min(Instant::now() + Duration::from_millis(500));
            tokio::select! {
                msg = rx.recv() => {
                    let Some(msg) = msg else { return };
                    if let Input::Shutdown(done) = msg {
                        self.shutdown();
                        let _ = done.send(());
                        return;
                    }
                    self.handle(msg);
                }
                _ = tokio::time::sleep_until(deadline) => {
                    let now = self.now();
                    self.core.handle_tick(now);
                }
            }
            let now = self.now();
            if let Some((state, reason)) = self.machine.tick(now) {
                self.apply_state(now, state, reason);
            }
            self.execute();
            self.sync_pairing_window();
        }
    }

    fn handle(&mut self, msg: Input) {
        let now = self.now();
        match msg {
            Input::Connected {
                id,
                conn,
                role,
                control,
                closed,
                pair,
            } => {
                let peer = conn.peer();
                let trusted = self.trust.get(&peer).filter(|p| !p.is_expired(unix_now()));
                let connected_peers = self.core.peers().len();
                if trusted.is_some()
                    && !self.core.peers().iter().any(|p| p.id == peer)
                    && !self.license.allows_peer_count(connected_peers + 1)
                {
                    warn!(%peer, connected_peers, "{FREE_DEVICE_LIMIT_MSG}");
                    conn.close(CloseCode::RATE_LIMITED, FREE_DEVICE_LIMIT_MSG);
                    let _ = closed.send(CloseInfo {
                        by: ClosedBy::Local,
                        code: Some(CloseCode::RATE_LIMITED),
                        reason: FREE_DEVICE_LIMIT_MSG.to_owned(),
                    });
                    return;
                }
                let mut writers = HashMap::new();
                writers.insert(ChannelClass::Control, control);
                tokio::spawn(accept_streams(id, conn.clone(), self.input.clone()));
                tokio::spawn(read_datagrams(id, conn.clone(), self.input.clone()));
                let input = self.input.clone();
                let watch_conn = conn.clone();
                tokio::spawn(async move {
                    let info = watch_conn.closed().await;
                    let _ = input.send(Input::Closed { conn: id, info });
                });
                self.conns.insert(
                    id,
                    ConnEntry {
                        conn,
                        writers,
                        closed: Some(closed),
                    },
                );
                let mut session = [0u8; 16];
                session[..8].copy_from_slice(&id.0.to_le_bytes());
                self.core.handle_connected(
                    now,
                    ConnectInfo {
                        conn: id,
                        role,
                        peer,
                        trusted: trusted.is_some(),
                        granted: trusted.map(|t| t.granted).unwrap_or_default(),
                        pair,
                        session: SessionToken(session),
                    },
                );
            }
            Input::Frame {
                conn,
                channel,
                bytes,
            } => self.core.handle_frame(now, conn, channel, &bytes),
            Input::Datagram { conn, bytes } => self.core.handle_datagram(now, conn, &bytes),
            Input::Violation { conn, reason } => {
                self.core
                    .close(conn, CloseCode::PROTOCOL_VIOLATION, &reason);
            }
            Input::Closed { conn, info } => {
                let code = match info.by {
                    ClosedBy::Transport => None,
                    _ => info.code,
                };
                self.core.handle_closed(now, conn, code);
                if let Some(mut entry) = self.conns.remove(&conn)
                    && let Some(tx) = entry.closed.take()
                {
                    let _ = tx.send(info);
                }
            }
            Input::State(cmd) => {
                if let Some((state, reason)) = self.machine.command(cmd) {
                    self.apply_state(now, state, reason);
                }
            }
            Input::Network(fp) => self.machine.network_seen(now, fp),
            Input::SetLayout(screens) => {
                if let Err(e) = self.core.set_layout(now, screens) {
                    warn!("the edited layout is invalid: {e}");
                }
            }
            Input::Profiles(reply) => {
                let current = self.machine.current_profile().map(|p| p.name.clone());
                let _ = reply.send((self.machine.profiles().to_vec(), current));
            }
            Input::SaveProfile {
                name,
                auto_join,
                reply,
            } => {
                let r = self
                    .machine
                    .save_profile(&name, auto_join)
                    .map(|_| ())
                    .map_err(str::to_owned);
                if r.is_ok() {
                    self.save_profiles();
                }
                let _ = reply.send(r);
            }
            Input::ForgetProfile { name, reply } => {
                let ok = self.machine.forget_profile(&name);
                if ok {
                    self.save_profiles();
                }
                let _ = reply.send(ok);
            }
            Input::Revoke(peer) => self.core.revoke(&peer),
            Input::SetGrants(peer, granted) => self.core.set_grants(&peer, granted),
            Input::OpenPairing(reply) => {
                let result = self
                    .core
                    .open_pairing(now, bridge_core::PAIRING_WINDOW)
                    .map(|(code, qr)| (code, qr, bridge_core::PAIRING_WINDOW))
                    .map_err(|e| e.to_string());
                let _ = reply.send(result);
            }
            Input::ClosePairing => self.core.close_pairing(),
            Input::Local { feature, event } => self.core.handle_local(now, feature, event),
            Input::SetScreens(screens) => self.core.set_local_screens(now, screens),
            Input::Shutdown(_) => {}
        }
    }

    /// The TLS verifier lets unknown certificates in only while the core's window is open.
    fn sync_pairing_window(&self) {
        let now = self.now();
        let until = self
            .core
            .pairing_expires()
            .filter(|_| self.core.pairing_open(now))
            .map(|e| (self.start + e.as_duration()).into_std());
        self.trust.set_pairing_until(until);
    }

    fn execute(&mut self) {
        while let Some(action) = self.core.poll_action() {
            match action {
                Action::Send {
                    conn,
                    channel,
                    envelope,
                } => self.send(conn, channel, envelope),
                Action::SendDatagram { conn, bytes } => {
                    if let Some(e) = self.conns.get(&conn) {
                        let _ = e.conn.send_datagram(Bytes::from(bytes));
                    }
                }
                Action::Close { conn, code, reason } => {
                    if let Some(e) = self.conns.get(&conn) {
                        debug!(peer = %e.conn.peer(), ?code, "closing: {reason}");
                        let flushed = e.writers.get(&ChannelClass::Control).is_some_and(|w| {
                            w.send(WriterMsg::CloseAfter {
                                conn: e.conn.clone(),
                                code,
                                reason: reason.clone(),
                            })
                            .is_ok()
                        });
                        let c = e.conn.clone();
                        if flushed {
                            // Fallback in case the control stream is stuck.
                            tokio::spawn(async move {
                                tokio::time::sleep(CLOSE_FLUSH_LIMIT * 2).await;
                                c.close(code, &reason);
                            });
                        } else {
                            c.close(code, &reason);
                        }
                    }
                }
                Action::Event(event) => {
                    let peers_changed = matches!(
                        event,
                        CoreEvent::PeerUp(_) | CoreEvent::PeerDown { .. } | CoreEvent::Clock { .. }
                    );
                    self.on_event(&event);
                    if let CoreEvent::PeerUp(ref p) = event
                        && !self.license.allows_peer_count(self.core.peers().len())
                    {
                        warn!(peer = %p.id, "{FREE_DEVICE_LIMIT_MSG}");
                        let to_close: Vec<ConnId> = self
                            .conns
                            .iter()
                            .filter(|(_, e)| e.conn.peer() == p.id)
                            .map(|(cid, _)| *cid)
                            .collect();
                        for cid in to_close {
                            self.core
                                .close(cid, CloseCode::RATE_LIMITED, FREE_DEVICE_LIMIT_MSG);
                        }
                    }
                    if peers_changed {
                        self.refresh_status();
                    }
                    let _ = self.events.send(NodeEvent::Core(event));
                }
            }
        }
    }

    fn on_event(&self, event: &CoreEvent) {
        match event {
            CoreEvent::Paired { peer, role, .. } => {
                info!(%peer, ?role, "paired");
                if self.trust.get(peer).is_none() {
                    self.trust.insert(TrustedPeer::own_device(*peer));
                }
            }
            CoreEvent::PeerUp(p) => {
                let addr = self
                    .conns
                    .values()
                    .find(|c| c.conn.peer() == p.id)
                    .map(|c| c.conn.remote())
                    .map(|PeerAddr::Ip(a)| a);
                self.trust.note_seen(&p.id, &p.name, addr);
            }
            CoreEvent::PeerDown { peer, .. } => {
                self.peer_telemetry
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .remove(peer);
            }
            CoreEvent::Unpaired { peer } => {
                info!(%peer, "the peer revoked our pairing");
                self.trust.remove(peer);
            }
            CoreEvent::LayoutChanged(l) => {
                self.status.lock().unwrap_or_else(|p| p.into_inner()).layout = Some(l.clone());
            }
            CoreEvent::Rejected { code, message, .. } => {
                warn!(?code, "connection rejected: {message}")
            }
            CoreEvent::PairingFailed { peer, reason, .. } => {
                warn!(%peer, "pairing failed: {reason}")
            }
            _ => {}
        }
    }

    fn send(&mut self, conn: ConnId, channel: ChannelClass, envelope: Vec<u8>) {
        let Some(entry) = self.conns.get_mut(&conn) else {
            return;
        };
        let mut frame = Vec::with_capacity(envelope.len() + 4);
        if encode_frame(&envelope, channel.max_frame_len(), &mut frame).is_err() {
            warn!(?channel, len = envelope.len(), "dropping oversized frame");
            return;
        }
        let writer = entry.writers.entry(channel).or_insert_with(|| {
            let (tx, rx) = mpsc::unbounded_channel();
            let c = entry.conn.clone();
            let priority = self.core.scheduler().plan(channel).priority;
            tokio::spawn(async move {
                let Ok(mut send) = c.open_uni(priority).await else {
                    return;
                };
                if send.write_all(&[channel.stream_tag()]).await.is_err() {
                    return;
                }
                write_frames(&mut *send, rx).await;
            });
            tx
        });
        let _ = writer.send(WriterMsg::Frame(frame));
    }

    fn apply_state(&mut self, now: Micros, state: DeviceState, reason: StateReason) {
        info!(?state, reason = reason.0, "device state");
        let was_left = self.core.local_state() == DeviceState::Left;
        self.core.set_local_state(now, state, reason);
        self.status.lock().unwrap_or_else(|p| p.into_inner()).state = state;
        let Some(inner) = self.node.upgrade() else {
            return;
        };
        let node = NodeHandle { inner };
        match state {
            DeviceState::Left => {
                node.inner
                    .left
                    .store(true, std::sync::atomic::Ordering::Release);
                // The status message goes first; the connections close right after it.
                for conn in self.conns.keys().copied().collect::<Vec<_>>() {
                    self.core.close(conn, CloseCode::LEAVING, "left the group");
                }
                node.announce(AdState::Left);
            }
            DeviceState::Paused => node.announce(AdState::Paused),
            DeviceState::Connected => {
                node.inner
                    .left
                    .store(false, std::sync::atomic::Ordering::Release);
                node.announce(AdState::Connected);
                if was_left {
                    node.redial_all();
                }
            }
        }
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .network_profile = self.machine.current_profile().map(|p| p.name.clone());
        let _ = self.events.send(NodeEvent::StateChanged(state));
    }

    fn save_profiles(&self) {
        let Some(path) = &self.profiles_path else {
            return;
        };
        if let Err(e) = crate::profiles::save(path, self.machine.profiles()) {
            warn!("cannot save network profiles: {e}");
        }
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .network_profile = self.machine.current_profile().map(|p| p.name.clone());
    }

    fn refresh_status(&mut self) {
        let peers: Vec<PeerInfo> = self.core.peers();
        let set: HashSet<DeviceId> = peers.iter().map(|p| p.id).collect();
        self.connected.send_replace(set);
        let tele = self
            .peer_telemetry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let mut status = self.status.lock().unwrap_or_else(|p| p.into_inner());
        status.state = self.core.local_state();
        status.peers = peers
            .into_iter()
            .map(|p| {
                let clock = self.core.clock(&p.id);
                let telemetry = tele.get(&p.id).cloned();
                PeerStatus {
                    id: p.id,
                    name: p.name,
                    platform: p.platform,
                    app_version: p.app_version,
                    rtt_us: clock.map(|c| c.min_rtt),
                    clock_offset_us: clock.map(|c| c.offset),
                    state: self
                        .core
                        .peer_state(&p.id)
                        .unwrap_or(DeviceState::Connected),
                    telemetry,
                }
            })
            .collect();
    }

    fn shutdown(&mut self) {
        for e in self.conns.values() {
            e.conn.close(CloseCode::NORMAL, "shutdown");
        }
    }
}

/// Binds the QUIC transport for a node with production defaults.
pub fn bind_transport(
    addr: SocketAddr,
    identity: bridge_transport::DeviceIdentity,
    trust: Arc<TrustStore>,
) -> Result<QuicTransport, TransportError> {
    QuicTransport::bind(addr, identity, trust, QuicOptions::default())
}
