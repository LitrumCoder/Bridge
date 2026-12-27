//! UniFFI bindings of the Bridge node for Android (`bridge_ffi`).

mod clipboard;
mod control;
mod touchpad;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bridge_core::state::{NetworkFingerprint, StateCommand};
use bridge_core::{CoreEvent, PairingSecret};
use bridge_daemon::{
    LicenseStore, NodeBuilder, NodeEvent, NodeHandle, TrustStore, bind_transport, network_doctor,
    parse_pairing_uri, profiles, wol,
};
use bridge_discovery::{DiscoveryEvent, LanDiscovery, UDP_BEACON_PORT};
use bridge_feature_clipboard::{ClipboardConfig, ClipboardFeature};
use bridge_feature_control::{ControlConfig, ControlEvent, ControlFeature, ControlHandle};
use bridge_feature_files::{
    Direction, FilesConfig, FilesEvent, FilesFeature, FilesHandle, TransferState, TransferStatus,
};
use bridge_ipc::{
    DiagnosticSeverity, IncomingPairRequest, LicenseStatusDto, PeerTelemetry as IpcPeerTelemetry,
    PlatformCaps,
};
use bridge_protocol::control::DeviceState;
use bridge_protocol::fleet::{
    ControlCommand as WireControlCommand, StateRequest, validate_http_url,
};
use bridge_protocol::input::{HidUsage, MouseButton};
use bridge_protocol::{BoundedString, DeviceId, FeatureId, PermissionId, Platform, Validate};
use bridge_transport::{DeviceIdentity, ExpectedPeer};
use ring::digest::{SHA256, digest};
use tokio::runtime::Runtime;
use tokio::sync::broadcast;
use tracing::{debug, warn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::clipboard::AndroidClipboard;
use crate::control::{AndroidDeviceController, map_media_from_ffi};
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

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PeerTelemetry {
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub volume: Option<u8>,
    pub muted: bool,
    pub screen_locked: Option<bool>,
    pub active_network: Option<String>,
    pub app_version: String,
    pub can_volume: bool,
    pub can_media: bool,
    pub can_lock: bool,
    pub can_sleep: bool,
    pub can_display_off: bool,
    pub can_open_url: bool,
    pub can_ping: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiPeer {
    pub id: String,
    pub fingerprint: String,
    pub name: Option<String>,
    pub platform: String,
    pub app_version: Option<String>,
    pub connected: bool,
    pub state: String,
    pub granted: Vec<u16>,
    pub rtt_us: Option<u64>,
    pub last_seen: Option<u64>,
    pub addrs: Vec<String>,
    pub mac_addrs: Vec<String>,
    pub telemetry: Option<PeerTelemetry>,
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

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct FfiIncomingPairRequest {
    pub device_id: String,
    pub fingerprint: String,
    pub sas: String,
    pub name: String,
    pub platform: String,
    pub addr: Option<String>,
    pub received_at: u64,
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

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMediaAction {
    PlayPause,
    Next,
    Prev,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ControlCommand {
    SetVolume { percent: u8 },
    SetMute { muted: bool },
    Media { action: FfiMediaAction },
    LockScreen,
    Sleep,
    DisplayOff,
    OpenUrl { url: String },
    PingDevice,
    Pause,
    Resume,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ControlResult {
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum AndroidControlEvent {
    SetVolume { percent: u8 },
    SetMute { muted: bool },
    Media { action: FfiMediaAction },
    OpenUrl { url: String },
    Ping,
    LockScreen,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct DiagnosticIssue {
    pub code: String,
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub recommendation: String,
    pub auto_fixable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct NetworkDiagnosis {
    pub os: String,
    pub selected_lan_ip: Option<String>,
    pub advertised_addrs: Vec<String>,
    pub vpn_default_route: bool,
    pub vpn_adapter_names: Vec<String>,
    pub mdns_active: bool,
    pub udp_beacon_active: bool,
    pub udp_beacon_port: u16,
    pub quic_port: u16,
    pub issues: Vec<DiagnosticIssue>,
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
    IncomingPairingRequest {
        request: FfiIncomingPairRequest,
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
    ControlCommand {
        command: AndroidControlEvent,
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

#[uniffi::export]
pub fn is_valid_open_url(url: String) -> bool {
    validate_http_url(url.trim()).is_ok()
}

#[derive(uniffi::Object)]
pub struct BridgeNode {
    rt: Runtime,
    node: NodeHandle,
    files: FilesHandle,
    touchpad: TouchpadHandle,
    control: ControlHandle,
    controller: Arc<AndroidDeviceController>,
    clipboard: Arc<AndroidClipboard>,
    device_name: Mutex<String>,
    last_network_fp: Mutex<Option<NetworkFingerprint>>,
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
        let controller = Arc::new(AndroidDeviceController::new(emit.clone()));

        let setup = rt.block_on(async {
            let listen = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), config.port);
            let transport = bind_transport(listen, identity, trust.clone())
                .map_err(|e| FfiError::msg(format!("transport: {e}")))?;
            let trust_ctrl = trust.clone();
            let mut builder = NodeBuilder::new(config.name.clone(), trust)
                .license(license)
                .platform(Platform::ANDROID)
                .hide_name(config.hide_name)
                .profiles(saved_profiles, Some(profiles_path));

            if config.enable_mdns {
                match LanDiscovery::start(device_id) {
                    Ok(lan) => builder = builder.discovery(lan),
                    Err(e) => warn!("LAN discovery disabled on Android node: {e}"),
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

            let (ctrl_tx, mut ctrl_rx) = tokio::sync::mpsc::unbounded_channel();
            let (mut control_feature, control_handle) = ControlFeature::new(
                controller.clone(),
                ControlConfig::default(),
                builder.local_sender(FeatureId::CONTROL).into_post(),
            );
            control_feature = control_feature.on_event(Arc::new(move |ev| {
                let _ = ctrl_tx.send(ev);
            }));
            builder = builder
                .feature(control_feature)
                .map_err(|e| FfiError::msg(format!("control feature: {e}")))?;

            let node = builder
                .start(transport)
                .map_err(|e| FfiError::msg(format!("start node: {e}")))?;

            let node_ctrl = node.clone();
            let emit_ctrl = emit.clone();
            tokio::spawn(async move {
                while let Some(ev) = ctrl_rx.recv().await {
                    match ev {
                        ControlEvent::TelemetryUpdated {
                            peer,
                            telemetry,
                            updated_at_ms,
                        } => {
                            if !telemetry.lan_macs.is_empty() {
                                trust_ctrl.note_lan_macs(&peer, &telemetry.lan_macs);
                            }
                            let dto = IpcPeerTelemetry::from_wire(&telemetry, updated_at_ms);
                            node_ctrl.set_peer_telemetry(peer, Some(dto));
                            emit_ctrl(FfiNodeEvent::PeersChanged);
                        }
                        ControlEvent::TelemetryCleared { peer } => {
                            node_ctrl.set_peer_telemetry(peer, None);
                            emit_ctrl(FfiNodeEvent::PeersChanged);
                        }
                        ControlEvent::Pinged { .. } => {
                            // Delivered uniformly via AndroidDeviceController::ping().
                        }
                        ControlEvent::StateRequested { request, .. } => {
                            let cmd = match request {
                                StateRequest::Pause => StateCommand::Pause,
                                StateRequest::Resume => StateCommand::Resume,
                            };
                            node_ctrl.set_state(cmd);
                        }
                    }
                }
            });

            let rx = node.subscribe();
            tokio::spawn(forward_node_events(rx, listener));
            Ok::<_, FfiError>((node, files_handle, touchpad_handle, control_handle))
        })?;

        Ok(Arc::new(Self {
            rt,
            node: setup.0,
            files: setup.1,
            touchpad: setup.2,
            control: setup.3,
            controller,
            clipboard,
            device_name: Mutex::new(config.name),
            last_network_fp: Mutex::new(None),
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
                    app_version: live
                        .map(|p| p.app_version.clone())
                        .filter(|v| !v.is_empty()),
                    connected: live.is_some(),
                    state: live
                        .map(|p| state_label(p.state))
                        .unwrap_or_else(|| "offline".to_owned()),
                    granted: t.granted.into_iter().map(|g| g.0).collect(),
                    rtt_us: live.and_then(|p| p.rtt_us),
                    last_seen: t.last_seen,
                    addrs: t.addrs.into_iter().map(|a| a.to_string()).collect(),
                    mac_addrs: t.mac_addrs,
                    telemetry: live
                        .and_then(|p| p.telemetry.as_ref())
                        .map(map_peer_telemetry),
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
                addrs: bridge_discovery::sort_and_filter_peer_addrs(d.addrs)
                    .into_iter()
                    .map(|a| a.to_string())
                    .collect(),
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
        let (addrs, expect) = self.resolve_pair_target(&target)?;
        let id = self
            .rt
            .block_on(self.node.pair_addrs(&addrs, expect, secret))
            .map_err(|e| FfiError::msg(e.to_string()))?;
        Ok(id.to_base32())
    }

    pub fn pair_uri(&self, uri: String) -> Result<String, FfiError> {
        let parsed = parse_pairing_uri(&uri)
            .ok_or_else(|| FfiError::msg("invalid Bridge pairing QR URI"))?;
        if parsed.addrs.is_empty() {
            return Err(FfiError::msg(
                "pairing QR URI contains no reachable address",
            ));
        }
        let id = self
            .rt
            .block_on(self.node.pair_addrs(
                &parsed.addrs,
                ExpectedPeer::Device(parsed.device),
                parsed.secret,
            ))
            .map_err(|e| FfiError::msg(e.to_string()))?;
        Ok(id.to_base32())
    }

    pub fn request_pairing(&self, target: String) -> Result<String, FfiError> {
        let (addrs, expect) = self.resolve_pair_target(&target)?;
        let id = self
            .rt
            .block_on(self.node.request_pairing(&addrs, expect))
            .map_err(|e| FfiError::msg(e.to_string()))?;
        Ok(id.to_base32())
    }

    pub fn pending_pairing_requests(&self) -> Vec<FfiIncomingPairRequest> {
        self.node
            .pending_pairing_requests()
            .into_iter()
            .map(map_pair_request)
            .collect()
    }

    pub fn accept_pairing(&self, device: String) -> Result<String, FfiError> {
        self.node
            .accept_pairing(&device)
            .map(|id| id.to_base32())
            .map_err(FfiError::msg)
    }

    pub fn decline_pairing(&self, device: String) -> Result<String, FfiError> {
        self.node
            .decline_pairing(&device)
            .map(|id| id.to_base32())
            .map_err(FfiError::msg)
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
        let changed = {
            let mut prev = self
                .last_network_fp
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let c = *prev != fp;
            *prev = fp;
            c
        };
        self.node.network_seen(fp);
        if changed {
            self.node.on_network_changed();
        }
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

    pub fn send_control(
        &self,
        device: String,
        command: ControlCommand,
    ) -> Result<ControlResult, FfiError> {
        if !self.node.license().allows_fleet_control() {
            return Err(FfiError::msg(
                "Fleet Control requires Bridge Pro (activate a license in Settings)",
            ));
        }
        let peer = resolve_peer(&self.node, &device)?;
        let wire_cmd = map_control_command(command)?;
        let res = self
            .rt
            .block_on(self.control.send_command(peer, wire_cmd))
            .map_err(FfiError::msg)?;
        Ok(ControlResult {
            ok: res.ok,
            message: res.message.as_str().to_owned(),
        })
    }

    pub fn wake_peer(&self, device: String) -> Result<(), FfiError> {
        if !self.node.license().allows_fleet_control() {
            return Err(FfiError::msg(
                "Wake-on-LAN requires Bridge Pro (activate a license in Settings)",
            ));
        }
        let peer_id = resolve_peer(&self.node, &device)?;
        let peer = self
            .node
            .trust()
            .get(&peer_id)
            .ok_or_else(|| FfiError::msg(format!("unknown paired device {device}")))?;
        wol::wake_peer(&peer.mac_addrs, &peer.addrs)
            .map(|_| ())
            .map_err(FfiError::msg)
    }

    pub fn update_local_telemetry(
        &self,
        battery_percent: Option<u8>,
        battery_charging: bool,
        volume: Option<u8>,
        muted: bool,
        screen_locked: Option<bool>,
        active_network: Option<String>,
    ) {
        self.controller.update_telemetry(
            battery_percent,
            battery_charging,
            volume,
            muted,
            screen_locked,
            active_network,
        );
        self.control.refresh_telemetry();
    }

    pub fn diagnose_network(&self) -> NetworkDiagnosis {
        let disc = self.node.discovery_diagnostics();
        let ctx = network_doctor::DoctorContext {
            quic_port: self.node.listen_addr().port(),
            advertised_addrs: self.node.advertised_addrs(),
            mdns_active: disc.mdns_active,
            udp_beacon_active: disc.udp_beacon_active,
            udp_beacon_port: if disc.udp_beacon_port == 0 {
                UDP_BEACON_PORT
            } else {
                disc.udp_beacon_port
            },
            caps: PlatformCaps {
                os: "android".into(),
                session: "android".into(),
                input_capture: true,
                input_inject: true,
                clipboard: true,
                ..PlatformCaps::default()
            },
        };
        let diag = network_doctor::diagnose_network(&ctx);
        NetworkDiagnosis {
            os: diag.os,
            selected_lan_ip: diag.selected_lan_ip,
            advertised_addrs: diag.advertised_addrs,
            vpn_default_route: diag.vpn_default_route,
            vpn_adapter_names: diag.vpn_adapter_names,
            mdns_active: diag.mdns_active,
            udp_beacon_active: diag.udp_beacon_active,
            udp_beacon_port: diag.udp_beacon_port,
            quic_port: diag.quic_port,
            issues: diag
                .issues
                .into_iter()
                .map(|i| DiagnosticIssue {
                    code: i.code,
                    severity: match i.severity {
                        DiagnosticSeverity::Info => "info".into(),
                        DiagnosticSeverity::Warning => "warning".into(),
                        DiagnosticSeverity::Error => "error".into(),
                    },
                    title: i.title,
                    detail: i.detail,
                    recommendation: i.recommendation,
                    auto_fixable: i.auto_fixable,
                })
                .collect(),
        }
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
    fn resolve_pair_target(
        &self,
        target: &str,
    ) -> Result<(Vec<SocketAddr>, ExpectedPeer), FfiError> {
        let trimmed = target.trim();
        if let Ok(addr) = trimmed.parse::<SocketAddr>() {
            return Ok((vec![addr], ExpectedPeer::Any));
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
        let addrs = bridge_discovery::sort_and_filter_peer_addrs(found.addrs.clone());
        if addrs.is_empty() {
            return Err(FfiError::msg("nearby device announced no address"));
        }
        Ok((addrs, ExpectedPeer::Device(found.id)))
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
                NodeEvent::IncomingPairingRequest(req) => {
                    listener.on_event(FfiNodeEvent::IncomingPairingRequest {
                        request: map_pair_request(req),
                    });
                }
            },
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                debug!(skipped, "ffi node event listener lagged");
            }
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

fn map_control_command(command: ControlCommand) -> Result<WireControlCommand, FfiError> {
    let wire = match command {
        ControlCommand::SetVolume { percent } => WireControlCommand::SetVolume(percent),
        ControlCommand::SetMute { muted } => WireControlCommand::SetMute(muted),
        ControlCommand::Media { action } => WireControlCommand::Media(map_media_from_ffi(action)),
        ControlCommand::LockScreen => WireControlCommand::LockScreen,
        ControlCommand::Sleep => WireControlCommand::Sleep,
        ControlCommand::DisplayOff => WireControlCommand::DisplayOff,
        ControlCommand::OpenUrl { url } => {
            let trimmed = url.trim().to_owned();
            let bounded = BoundedString::new(trimmed)
                .ok_or_else(|| FfiError::msg("url exceeds maximum length"))?;
            WireControlCommand::OpenUrl(bounded)
        }
        ControlCommand::PingDevice => WireControlCommand::PingDevice,
        ControlCommand::Pause => WireControlCommand::RequestState(StateRequest::Pause),
        ControlCommand::Resume => WireControlCommand::RequestState(StateRequest::Resume),
    };
    wire.validate().map_err(|e| FfiError::msg(e.to_string()))?;
    Ok(wire)
}

fn map_peer_telemetry(t: &IpcPeerTelemetry) -> PeerTelemetry {
    PeerTelemetry {
        battery_percent: t.battery_percent,
        battery_charging: t.battery_charging,
        volume: t.volume,
        muted: t.muted,
        screen_locked: t.screen_locked,
        active_network: t.active_network.clone(),
        app_version: t.app_version.clone(),
        can_volume: t.capabilities.volume,
        can_media: t.capabilities.media,
        can_lock: t.capabilities.lock_screen,
        can_sleep: t.capabilities.sleep,
        can_display_off: t.capabilities.display_off,
        can_open_url: t.capabilities.open_url,
        can_ping: t.capabilities.ping,
    }
}

fn map_pair_request(req: IncomingPairRequest) -> FfiIncomingPairRequest {
    FfiIncomingPairRequest {
        device_id: req.device.to_base32(),
        fingerprint: req.fingerprint,
        sas: req.sas,
        name: req.name,
        platform: req.platform,
        addr: req.addr,
        received_at: req.received_at,
        expires_secs: req.expires_secs,
    }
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
