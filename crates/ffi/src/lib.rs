//! UniFFI bindings of the Bridge node for Android (`bridge_ffi`).

mod clipboard;
mod touchpad;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bridge_core::state::{NetworkFingerprint, StateCommand};
use bridge_core::{CoreEvent, PairingSecret};
use bridge_daemon::{
    LicenseStore, NodeBuilder, NodeEvent, NodeHandle, TrustStore, bind_transport,
    parse_pairing_uri, profiles,
};
use bridge_discovery::{DiscoveryEvent, MdnsDiscovery};
use bridge_feature_clipboard::{ClipboardConfig, ClipboardFeature};
use bridge_feature_files::{
    Direction, FilesConfig, FilesEvent, FilesFeature, FilesHandle, TransferState, TransferStatus,
};
use bridge_ipc::LicenseStatusDto;
use bridge_protocol::control::DeviceState;
use bridge_protocol::input::{HidUsage, MouseButton};
use bridge_protocol::{DeviceId, FeatureId, PermissionId, Platform};
use bridge_transport::{DeviceIdentity, ExpectedPeer};
use ring::digest::{SHA256, digest};
use tokio::runtime::Runtime;
use tokio::sync::broadcast;
use tracing::{debug, warn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::clipboard::AndroidClipboard;
use crate::touchpad::{TouchpadFeature, TouchpadHandle};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("{detail}")]
    Message { detail: String },
}

impl FfiError {
    fn msg(detail: impl Into<String>) -> Self {
        Self::Message {
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiConfig {
    pub name: String,
    pub data_dir: String,
    pub incoming_dir: String,
    pub port: u16,
    pub hide_name: bool,
    pub confirm_incoming_files: bool,
    pub enable_mdns: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPeer {
    pub id: String,
    pub fingerprint: String,
    pub name: Option<String>,
    pub platform: String,
    pub connected: bool,
    pub state: String,
    pub granted: Vec<u16>,
    pub rtt_us: Option<u64>,
    pub last_seen: Option<u64>,
    pub addrs: Vec<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiNearby {
    pub id: String,
    pub fingerprint: String,
    pub name: Option<String>,
    pub addrs: Vec<String>,
    pub paired: bool,
    pub state: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiStatus {
    pub device_id: String,
    pub fingerprint: String,
    pub name: String,
    pub listen_addr: String,
    pub state: String,
    pub network_profile: Option<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPairingInvite {
    pub code: String,
    pub qr_uri: String,
    pub expires_secs: u64,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiQrPreview {
    pub device_id: String,
    pub fingerprint: String,
    pub addrs: Vec<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiTransfer {
    pub id: String,
    pub device_id: String,
    pub outgoing: bool,
    pub items: u32,
    pub bytes: u64,
    pub done_bytes: u64,
    pub resumed_bytes: u64,
    pub state: String,
    pub names: Vec<String>,
    pub saved_paths: Vec<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiProfile {
    pub name: String,
    pub auto_join: bool,
    pub networks: u32,
    pub current: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct LicenseStatus {
    pub tier: String,
    pub active: bool,
    pub holder: Option<String>,
    pub license_id: Option<String>,
    pub expires_at: Option<u64>,
    pub trial_days_left: u32,
    pub max_devices: u32,
    pub fleet_control_enabled: bool,
    pub advanced_midi_enabled: bool,
    pub expired: bool,
}

impl From<LicenseStatusDto> for LicenseStatus {
    fn from(dto: LicenseStatusDto) -> Self {
        Self {
            tier: dto.tier,
            active: dto.active,
            holder: dto.holder,
            license_id: dto.license_id,
            expires_at: dto.expires_at,
            trial_days_left: dto.trial_days_left,
            max_devices: dto.max_devices,
            fleet_control_enabled: dto.fleet_control_enabled,
            advanced_midi_enabled: dto.advanced_midi_enabled,
            expired: dto.expired,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl From<FfiMouseButton> for MouseButton {
    fn from(value: FfiMouseButton) -> Self {
        match value {
            FfiMouseButton::Left => Self::Left,
            FfiMouseButton::Right => Self::Right,
            FfiMouseButton::Middle => Self::Middle,
            FfiMouseButton::Back => Self::Back,
            FfiMouseButton::Forward => Self::Forward,
        }
    }
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiNodeEvent {
    PeersChanged,
    NearbyChanged,
    StateChanged {
        state: String,
    },
    Paired {
        device_id: String,
        fingerprint: String,
    },
    PairingFailed {
        reason: String,
    },
    Unpaired {
        device_id: String,
    },
    IncomingTransfer {
        id: String,
        device_id: String,
        items: u32,
        bytes: u64,
        names: Vec<String>,
    },
    TransferUpdated {
        transfer: FfiTransfer,
    },
    ClipboardText {
        text: String,
    },
    ClipboardImage {
        png: Vec<u8>,
    },
}

#[uniffi::export(with_foreign)]
pub trait BridgeEventListener: Send + Sync {
    fn on_event(&self, event: FfiNodeEvent);
}

#[uniffi::export]
pub fn bridge_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[uniffi::export]
pub fn parse_qr_uri(uri: String) -> Option<FfiQrPreview> {
    let parsed = parse_pairing_uri(&uri)?;
    Some(FfiQrPreview {
        device_id: parsed.device.to_base32(),
        fingerprint: parsed.device.fingerprint(),
        addrs: parsed.addrs.into_iter().map(|a| a.to_string()).collect(),
    })
}

#[derive(uniffi::Object)]
pub struct BridgeNode {
    rt: Runtime,
    node: NodeHandle,
    files: FilesHandle,
    touchpad: TouchpadHandle,
    clipboard: Arc<AndroidClipboard>,
    device_name: Mutex<String>,
    stopped: AtomicBool,
}

#[uniffi::export]
impl BridgeNode {
    #[uniffi::constructor]
    pub fn start(
        config: FfiConfig,
        listener: Arc<dyn BridgeEventListener>,
    ) -> Result<Arc<Self>, FfiError> {
        init_tracing();
        let data_dir = PathBuf::from(&config.data_dir);
        let incoming_dir = PathBuf::from(&config.incoming_dir);
        std::fs::create_dir_all(&data_dir).map_err(|e| FfiError::msg(format!("data_dir: {e}")))?;
        std::fs::create_dir_all(&incoming_dir)
            .map_err(|e| FfiError::msg(format!("incoming_dir: {e}")))?;

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("bridge-ffi")
            .build()
            .map_err(|e| FfiError::msg(format!("runtime: {e}")))?;

        let identity = DeviceIdentity::load_or_create(&data_dir.join("identity"))
            .map_err(|e| FfiError::msg(format!("identity: {e}")))?;
        let device_id = identity.id();
        let trust = TrustStore::open(&data_dir.join("trust.toml"))
            .map_err(|e| FfiError::msg(format!("trust store: {e}")))?;
        let license = LicenseStore::open(&data_dir.join("license.toml"))
            .map_err(|e| FfiError::msg(format!("license store: {e}")))?;
        let profiles_path = data_dir.join("profiles.toml");
        let saved_profiles = profiles::load(&profiles_path);

        let emit: Arc<dyn Fn(FfiNodeEvent) + Send + Sync> = {
            let listener = listener.clone();
            Arc::new(move |ev| listener.on_event(ev))
        };
        let clipboard = Arc::new(AndroidClipboard::new(emit.clone()));

        let setup = rt.block_on(async {
            let listen = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), config.port);
            let transport = bind_transport(listen, identity, trust.clone())
                .map_err(|e| FfiError::msg(format!("transport: {e}")))?;
            let mut builder = NodeBuilder::new(config.name.clone(), trust)
                .license(license)
                .platform(Platform::ANDROID)
                .hide_name(config.hide_name)
                .profiles(saved_profiles, Some(profiles_path));

            if config.enable_mdns {
                match MdnsDiscovery::start(device_id) {
                    Ok(mdns) => builder = builder.discovery(mdns),
                    Err(e) => warn!("mDNS discovery disabled on Android node: {e}"),
                }
            }

            let (link, incoming) = builder.bulk();
            let mut fcfg = FilesConfig::new(incoming_dir.clone());
            fcfg.staging_dir = incoming_dir.join(".staging");
            fcfg.confirm_incoming = config.confirm_incoming_files;
            let (mut files_feature, files_handle) = FilesFeature::new(
                fcfg,
                link,
                incoming,
                builder.local_sender(FeatureId::FILES).into_post(),
            );
            let emit_files = emit.clone();
            files_feature = files_feature.on_event(Arc::new(move |ev| match ev {
                FilesEvent::IncomingOffer {
                    id,
                    peer,
                    items,
                    bytes,
                    names,
                } => emit_files(FfiNodeEvent::IncomingTransfer {
                    id: id.to_string(),
                    device_id: peer.to_base32(),
                    items,
                    bytes,
                    names,
                }),
                FilesEvent::Updated(status) => emit_files(FfiNodeEvent::TransferUpdated {
                    transfer: map_transfer(status),
                }),
            }));
            builder = builder
                .feature(files_feature)
                .map_err(|e| FfiError::msg(format!("files feature: {e}")))?;

            let clip_feature = ClipboardFeature::new(
                clipboard.clone(),
                ClipboardConfig::default(),
                builder.local_sender(FeatureId::CLIPBOARD).into_post(),
            )
            .map_err(|e| FfiError::msg(format!("clipboard feature: {e}")))?;
            builder = builder
                .feature(clip_feature)
                .map_err(|e| FfiError::msg(format!("clipboard registration: {e}")))?;

            let (touchpad_feature, touchpad_handle) =
                TouchpadFeature::new(builder.local_sender(FeatureId::INPUT).into_post());
            builder = builder
                .feature(touchpad_feature)
                .map_err(|e| FfiError::msg(format!("touchpad feature: {e}")))?;

            let node = builder
                .start(transport)
                .map_err(|e| FfiError::msg(format!("start node: {e}")))?;
            let rx = node.subscribe();
            tokio::spawn(forward_node_events(rx, listener));
            Ok::<_, FfiError>((node, files_handle, touchpad_handle))
        })?;

        Ok(Arc::new(Self {
            rt,
            node: setup.0,
            files: setup.1,
            touchpad: setup.2,
            clipboard,
            device_name: Mutex::new(config.name),
            stopped: AtomicBool::new(false),
        }))
    }

    pub fn status(&self) -> FfiStatus {
        let s = self.node.status();
        let name = self
            .device_name
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        FfiStatus {
            device_id: s.device_id.to_base32(),
            fingerprint: s.device_id.fingerprint(),
            name,
            listen_addr: s.listen.to_string(),
            state: state_label(s.state),
            network_profile: s.network_profile,
        }
    }

    pub fn devices(&self) -> Vec<FfiPeer> {
        let status = self.node.status();
        self.node
            .trust()
            .all()
            .into_iter()
            .map(|t| {
                let live = status.peers.iter().find(|p| p.id == t.id);
                FfiPeer {
                    id: t.id.to_base32(),
                    fingerprint: t.id.fingerprint(),
                    name: live.map(|p| p.name.clone()).or(t.name),
                    platform: live
                        .map(|p| platform_label(p.platform))
                        .unwrap_or_else(|| "unknown".to_owned()),
                    connected: live.is_some(),
                    state: live
                        .map(|p| state_label(p.state))
                        .unwrap_or_else(|| "offline".to_owned()),
                    granted: t.granted.into_iter().map(|g| g.0).collect(),
                    rtt_us: live.and_then(|p| p.rtt_us),
                    last_seen: t.last_seen,
                    addrs: t.addrs.into_iter().map(|a| a.to_string()).collect(),
                }
            })
            .collect()
    }

    pub fn nearby(&self) -> Vec<FfiNearby> {
        let trust = self.node.trust();
        self.node
            .nearby()
            .into_iter()
            .map(|d| FfiNearby {
                id: d.id.to_base32(),
                fingerprint: d.id.fingerprint(),
                name: d.name,
                addrs: d.addrs.into_iter().map(|a| a.to_string()).collect(),
                paired: trust.get(&d.id).is_some(),
                state: format!("{:?}", d.state).to_lowercase(),
            })
            .collect()
    }

    pub fn open_pairing(&self) -> Result<FfiPairingInvite, FfiError> {
        let invite = self
            .rt
            .block_on(self.node.open_pairing())
            .map_err(|e| FfiError::msg(e.to_string()))?;
        Ok(FfiPairingInvite {
            code: invite.code,
            qr_uri: invite.qr_uri,
            expires_secs: invite.expires_in.as_secs(),
        })
    }

    pub fn close_pairing(&self) {
        self.node.close_pairing();
    }

    pub fn pair_code(&self, target: String, code: String) -> Result<String, FfiError> {
        let secret = PairingSecret::from_code(code.trim())
            .ok_or_else(|| FfiError::msg("pairing code must be 6 digits"))?;
        let (addr, expect) = self.resolve_pair_target(&target)?;
        let id = self
            .rt
            .block_on(self.node.pair(addr, expect, secret))
            .map_err(|e| FfiError::msg(e.to_string()))?;
        Ok(id.to_base32())
    }

    pub fn pair_uri(&self, uri: String) -> Result<String, FfiError> {
        let parsed = parse_pairing_uri(&uri)
            .ok_or_else(|| FfiError::msg("invalid Bridge pairing QR URI"))?;
        let addr = preferred_socket_addr(&parsed.addrs)
            .ok_or_else(|| FfiError::msg("pairing QR URI contains no reachable address"))?;
        let id = self
            .rt
            .block_on(
                self.node
                    .pair(addr, ExpectedPeer::Device(parsed.device), parsed.secret),
            )
            .map_err(|e| FfiError::msg(e.to_string()))?;
        Ok(id.to_base32())
    }

    pub fn connect_manual(&self, device_id: String, addr: String) -> Result<(), FfiError> {
        let id = resolve_peer(&self.node, &device_id)?;
        let sock: SocketAddr = addr
            .trim()
            .parse()
            .map_err(|e| FfiError::msg(format!("invalid address: {e}")))?;
        self.node.dial(sock, id);
        Ok(())
    }

    pub fn unpair(&self, device_id: String) -> Result<(), FfiError> {
        let id = resolve_peer(&self.node, &device_id)?;
        if !self.node.unpair(id) {
            return Err(FfiError::msg(format!("unknown device {device_id}")));
        }
        Ok(())
    }

    pub fn set_permissions(&self, device_id: String, granted: Vec<u16>) -> Result<(), FfiError> {
        let id = resolve_peer(&self.node, &device_id)?;
        let perms = granted.into_iter().map(PermissionId).collect();
        if !self.node.set_permissions(id, perms) {
            return Err(FfiError::msg(format!("unknown device {device_id}")));
        }
        Ok(())
    }

    pub fn set_state(&self, state: String) -> Result<(), FfiError> {
        let cmd = match state.trim().to_lowercase().as_str() {
            "pause" | "paused" => StateCommand::Pause,
            "resume" | "connected" => StateCommand::Resume,
            "leave" | "left" => StateCommand::Leave,
            "rejoin" => StateCommand::Rejoin,
            other => return Err(FfiError::msg(format!("unknown state command: {other}"))),
        };
        self.node.set_state(cmd);
        Ok(())
    }

    pub fn set_hide_name(&self, hide: bool) {
        self.node.set_hide_name(hide);
    }

    pub fn set_network_fingerprint(&self, identity_bytes: Option<Vec<u8>>) {
        let fp = identity_bytes.filter(|b| !b.is_empty()).map(|bytes| {
            let d = digest(&SHA256, &bytes);
            let mut out: NetworkFingerprint = [0u8; 32];
            out.copy_from_slice(d.as_ref());
            out
        });
        self.node.network_seen(fp);
    }

    pub fn profiles(&self) -> Vec<FfiProfile> {
        let (list, current) = self.rt.block_on(self.node.profiles());
        list.into_iter()
            .map(|p| FfiProfile {
                current: current.as_deref() == Some(p.name.as_str()),
                name: p.name,
                auto_join: p.auto_join,
                networks: p.fingerprints.len() as u32,
            })
            .collect()
    }

    pub fn save_profile(&self, name: String, auto_join: bool) -> Result<(), FfiError> {
        self.rt
            .block_on(self.node.save_profile(name, auto_join))
            .map_err(FfiError::msg)
    }

    pub fn forget_profile(&self, name: String) -> bool {
        self.rt.block_on(self.node.forget_profile(name))
    }

    pub fn send_files(&self, device_id: String, paths: Vec<String>) -> Result<String, FfiError> {
        let peer = resolve_peer(&self.node, &device_id)?;
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let id = self
            .rt
            .block_on(self.files.send(peer, paths))
            .map_err(FfiError::msg)?;
        Ok(id.to_string())
    }

    pub fn transfers(&self) -> Vec<FfiTransfer> {
        self.files
            .transfers()
            .into_iter()
            .map(map_transfer)
            .collect()
    }

    pub fn accept_transfer(&self, id: String) -> Result<(), FfiError> {
        let tid = resolve_transfer(&self.files, &id)?;
        self.files.accept(tid);
        Ok(())
    }

    pub fn decline_transfer(&self, id: String) -> Result<(), FfiError> {
        let tid = resolve_transfer(&self.files, &id)?;
        self.files.decline(tid);
        Ok(())
    }

    pub fn cancel_transfer(&self, id: String) -> Result<(), FfiError> {
        let tid = resolve_transfer(&self.files, &id)?;
        self.files.cancel(tid);
        Ok(())
    }

    pub fn set_confirm_incoming(&self, confirm: bool) {
        self.files.set_confirm_incoming(confirm);
    }

    pub fn push_clipboard_text(&self, text: String) {
        self.clipboard.push_text(text);
    }

    pub fn push_clipboard_image(&self, png: Vec<u8>) {
        self.clipboard.push_image(png);
    }

    pub fn touchpad_move(&self, device_id: String, dx: i32, dy: i32) -> Result<(), FfiError> {
        let peer = resolve_peer(&self.node, &device_id)?;
        self.touchpad.move_rel(peer, dx, dy);
        Ok(())
    }

    pub fn touchpad_button(
        &self,
        device_id: String,
        button: FfiMouseButton,
        down: bool,
    ) -> Result<(), FfiError> {
        let peer = resolve_peer(&self.node, &device_id)?;
        self.touchpad.button(peer, button.into(), down);
        Ok(())
    }

    pub fn touchpad_click(
        &self,
        device_id: String,
        button: FfiMouseButton,
    ) -> Result<(), FfiError> {
        let peer = resolve_peer(&self.node, &device_id)?;
        self.touchpad.click(peer, button.into());
        Ok(())
    }

    pub fn touchpad_wheel(&self, device_id: String, dx: i32, dy: i32) -> Result<(), FfiError> {
        let peer = resolve_peer(&self.node, &device_id)?;
        self.touchpad.wheel(peer, dx, dy);
        Ok(())
    }

    pub fn touchpad_key(
        &self,
        device_id: String,
        hid_usage: u16,
        down: bool,
    ) -> Result<(), FfiError> {
        if hid_usage > HidUsage::MAX {
            return Err(FfiError::msg(format!("invalid HID usage {hid_usage:#x}")));
        }
        let peer = resolve_peer(&self.node, &device_id)?;
        self.touchpad.key(peer, HidUsage(hid_usage), down);
        Ok(())
    }

    pub fn touchpad_text(&self, device_id: String, text: String) -> Result<(), FfiError> {
        let peer = resolve_peer(&self.node, &device_id)?;
        self.touchpad.text(peer, text);
        Ok(())
    }

    pub fn touchpad_release_all(&self, device_id: String) -> Result<(), FfiError> {
        let peer = resolve_peer(&self.node, &device_id)?;
        self.touchpad.release_all(peer);
        Ok(())
    }

    pub fn license_status(&self) -> LicenseStatus {
        self.node.license().status().into()
    }

    pub fn activate_license(&self, key: String) -> Result<LicenseStatus, FfiError> {
        self.node
            .license()
            .activate(&key)
            .map(LicenseStatus::from)
            .map_err(|e| FfiError::msg(e.to_string()))
    }

    pub fn clear_license(&self) -> LicenseStatus {
        self.node.license().clear().into()
    }

    pub fn shutdown(&self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        self.rt.block_on(self.node.shutdown());
    }
}

impl BridgeNode {
    fn resolve_pair_target(&self, target: &str) -> Result<(SocketAddr, ExpectedPeer), FfiError> {
        let trimmed = target.trim();
        if let Ok(addr) = trimmed.parse::<SocketAddr>() {
            return Ok((addr, ExpectedPeer::Any));
        }
        let needle = trimmed.to_lowercase();
        let matches: Vec<_> = self
            .node
            .nearby()
            .into_iter()
            .filter(|d| d.id.to_base32().starts_with(&needle))
            .collect();
        let [found] = matches.as_slice() else {
            return Err(FfiError::msg(format!(
                "{} nearby devices match {trimmed}; provide IP:port or full id",
                matches.len()
            )));
        };
        let addr = preferred_socket_addr(&found.addrs)
            .ok_or_else(|| FfiError::msg("nearby device announced no address"))?;
        Ok((addr, ExpectedPeer::Device(found.id)))
    }
}

impl Drop for BridgeNode {
    fn drop(&mut self) {
        if !self.stopped.swap(true, Ordering::AcqRel)
            && tokio::runtime::Handle::try_current().is_err()
        {
            self.rt.block_on(self.node.shutdown());
        }
    }
}

async fn forward_node_events(
    mut rx: broadcast::Receiver<NodeEvent>,
    listener: Arc<dyn BridgeEventListener>,
) {
    loop {
        match rx.recv().await {
            Ok(ev) => match ev {
                NodeEvent::Core(core) => match core {
                    CoreEvent::PeerUp(_)
                    | CoreEvent::PeerDown { .. }
                    | CoreEvent::PeerState { .. }
                    | CoreEvent::PeerPermissions { .. } => {
                        listener.on_event(FfiNodeEvent::PeersChanged);
                    }
                    CoreEvent::Paired { peer, .. } => {
                        listener.on_event(FfiNodeEvent::Paired {
                            device_id: peer.to_base32(),
                            fingerprint: peer.fingerprint(),
                        });
                        listener.on_event(FfiNodeEvent::PeersChanged);
                    }
                    CoreEvent::PairingFailed { reason, .. } => {
                        listener.on_event(FfiNodeEvent::PairingFailed { reason });
                    }
                    CoreEvent::Unpaired { peer } => {
                        listener.on_event(FfiNodeEvent::Unpaired {
                            device_id: peer.to_base32(),
                        });
                        listener.on_event(FfiNodeEvent::PeersChanged);
                    }
                    CoreEvent::Clock { .. }
                    | CoreEvent::Rejected { .. }
                    | CoreEvent::LayoutChanged(_) => {}
                },
                NodeEvent::DialStopped { .. } => listener.on_event(FfiNodeEvent::PeersChanged),
                NodeEvent::Nearby(DiscoveryEvent::Found(_) | DiscoveryEvent::Lost(_)) => {
                    listener.on_event(FfiNodeEvent::NearbyChanged);
                }
                NodeEvent::StateChanged(state) => listener.on_event(FfiNodeEvent::StateChanged {
                    state: state_label(state),
                }),
                NodeEvent::IncomingPairingRequest(_) => {}
            },
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                debug!(skipped, "ffi node event listener lagged");
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

fn preferred_socket_addr(addrs: &[SocketAddr]) -> Option<SocketAddr> {
    addrs
        .iter()
        .find(|a| a.is_ipv4() && !a.ip().is_loopback())
        .or_else(|| addrs.iter().find(|a| a.is_ipv4()))
        .or_else(|| addrs.first())
        .copied()
}

fn resolve_peer(node: &NodeHandle, text: &str) -> Result<DeviceId, FfiError> {
    let trimmed = text.trim();
    if let Some(id) = DeviceId::from_base32(trimmed) {
        return Ok(id);
    }
    let needle = trimmed.to_lowercase();
    let all = node.trust().all();
    let by_name: Vec<_> = all
        .iter()
        .filter(|p| {
            p.name
                .as_deref()
                .is_some_and(|n| n.to_lowercase() == needle)
        })
        .collect();
    if let [one] = by_name.as_slice() {
        return Ok(one.id);
    }
    let by_prefix: Vec<_> = all
        .iter()
        .filter(|p| p.id.to_base32().starts_with(&needle))
        .collect();
    match by_prefix.as_slice() {
        [one] => Ok(one.id),
        _ => Err(FfiError::msg(format!("unknown paired device {trimmed}"))),
    }
}

fn resolve_transfer(
    files: &FilesHandle,
    id: &str,
) -> Result<bridge_protocol::files::TransferId, FfiError> {
    let needle = id.trim().to_lowercase();
    files
        .transfers()
        .into_iter()
        .find(|t| t.id.to_string().starts_with(&needle))
        .map(|t| t.id)
        .ok_or_else(|| FfiError::msg(format!("unknown transfer {id}")))
}

fn map_transfer(s: TransferStatus) -> FfiTransfer {
    let state = match s.state {
        TransferState::Pending => "pending".to_owned(),
        TransferState::Running => "running".to_owned(),
        TransferState::Done => "done".to_owned(),
        TransferState::Cancelled => "cancelled".to_owned(),
        TransferState::Failed(why) => format!("failed: {why}"),
        TransferState::Declined(r) => format!("declined: {r:?}"),
    };
    FfiTransfer {
        id: s.id.to_string(),
        device_id: s.peer.to_base32(),
        outgoing: s.direction == Direction::Outgoing,
        items: s.items,
        bytes: s.bytes,
        done_bytes: s.done_bytes,
        resumed_bytes: s.resumed_bytes,
        state,
        names: s.names,
        saved_paths: s
            .saved_paths
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    }
}

fn state_label(state: DeviceState) -> String {
    match state {
        DeviceState::Connected => "connected".to_owned(),
        DeviceState::Paused => "paused".to_owned(),
        DeviceState::Left => "left".to_owned(),
    }
}

fn platform_label(p: Platform) -> String {
    match p {
        Platform::WINDOWS => "windows".to_owned(),
        Platform::MACOS => "macos".to_owned(),
        Platform::LINUX => "linux".to_owned(),
        Platform::ANDROID => "android".to_owned(),
        _ => "unknown".to_owned(),
    }
}

fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .try_init();
}
