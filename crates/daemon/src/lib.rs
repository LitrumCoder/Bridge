//! Node assembly: wires transport, discovery, platform services and features together,
//! and serves the local IPC API.

pub mod autostart;
mod bulk;
pub mod clip_history;
pub mod config;
pub mod license_store;
pub mod logbuf;
pub mod network_doctor;
mod node;
mod pairing_uri;
pub mod profiles;
mod trust;
pub mod wol;

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use bridge_core::PairingSecret;
use bridge_core::input::CaptureEvent;
use bridge_core::midi::JitterConfig;
use bridge_core::state::StateCommand;
use bridge_feature_clipboard::ClipboardHandle;
use bridge_feature_control::ControlHandle;
use bridge_feature_files::{Direction, FilesHandle, TransferState, TransferStatus};
use bridge_feature_input::InputControl;
use bridge_ipc::{
    DaemonSettings, DeviceEntry, FallbackInput, IpcHandler, MidiPortInfo, MidiStreamEntry,
    NearbyEntry, PairTarget, PlatformCaps, ProfileEntry, Request, Response, TransferEntry, UiEvent,
};
use bridge_protocol::fleet::ControlCommand;
use bridge_protocol::input::{HidUsage, MouseButton};
use bridge_protocol::{DeviceId, PermissionId};
use bridge_transport::ExpectedPeer;
use tokio::sync::{Notify, broadcast};

pub use clip_history::ClipboardHistory;
pub use license_store::LicenseStore;
pub use logbuf::{LogBuffer, LogLayer};
pub use node::{
    FREE_DEVICE_LIMIT_MSG, LocalSender, NodeBuilder, NodeError, NodeEvent, NodeHandle,
    bind_transport, derive_pairing_sas,
};
pub use pairing_uri::{PairingInvite, QrPayload, parse_pairing_uri};
pub use trust::{ALL_PERMISSIONS, TrustStore, TrustedPeer, unix_now};

pub const AUTOSTART_ID: &str = "BridgeDaemon";

/// Feature handles and runtime metadata the IPC API reaches into.
#[derive(Clone)]
pub struct Services {
    pub files: Option<FilesHandle>,
    pub midi: Option<bridge_feature_midi::MidiHandle>,
    pub input: Option<InputControl>,
    pub control: Option<ControlHandle>,
    pub clipboard: Option<ClipboardHandle>,
    pub clipboard_history: ClipboardHistory,
    pub events: UiEvents,
    pub logs: LogBuffer,
    pub caps: PlatformCaps,
    pub config_path: Option<PathBuf>,
    pub settings: Arc<Mutex<DaemonSettings>>,
    pub autostart_exe: Option<PathBuf>,
}

impl Default for Services {
    fn default() -> Self {
        let events = UiEvents::default();
        let logs = LogBuffer::new(events.sender());
        Self {
            files: None,
            midi: None,
            input: None,
            control: None,
            clipboard: None,
            clipboard_history: ClipboardHistory::default(),
            events,
            logs,
            caps: PlatformCaps::default(),
            config_path: None,
            settings: Arc::new(Mutex::new(DaemonSettings::default())),
            autostart_exe: None,
        }
    }
}

/// The last router and UI events, numbered for polling and broadcast for subscribers.
#[derive(Clone)]
pub struct UiEvents {
    log: Arc<Mutex<EventLog>>,
    tx: broadcast::Sender<UiEvent>,
}

type EventLog = (u64, std::collections::VecDeque<(u64, UiEvent)>);

impl Default for UiEvents {
    fn default() -> Self {
        let (tx, _) = broadcast::channel(256);
        Self {
            log: Arc::new(Mutex::new(EventLog::default())),
            tx,
        }
    }
}

impl UiEvents {
    pub fn sender(&self) -> broadcast::Sender<UiEvent> {
        self.tx.clone()
    }

    pub fn push(&self, e: UiEvent) {
        {
            let mut g = self.log.lock().unwrap_or_else(|p| p.into_inner());
            g.0 += 1;
            let n = g.0;
            g.1.push_back((n, e.clone()));
            if g.1.len() > 64 {
                g.1.pop_front();
            }
        }
        let _ = self.tx.send(e);
    }

    pub fn since(&self, since: u64) -> (u64, Vec<UiEvent>) {
        let g = self.log.lock().unwrap_or_else(|p| p.into_inner());
        (
            g.0,
            g.1.iter()
                .filter(|(n, _)| *n > since)
                .map(|(_, e)| e.clone())
                .collect(),
        )
    }
}

/// IPC request handler for a running node. `shutdown` is notified on `Request::Shutdown`.
pub fn ipc_handler(node: NodeHandle, shutdown: Arc<Notify>, services: Services) -> IpcHandler {
    Arc::new(move |req| {
        let node = node.clone();
        let shutdown = shutdown.clone();
        let services = services.clone();
        Box::pin(async move { handle_request(&node, &shutdown, &services, req).await })
    })
}

pub fn transfer_entry(s: TransferStatus) -> TransferEntry {
    let state = match s.state {
        TransferState::Pending => "pending".to_owned(),
        TransferState::Running => "running".to_owned(),
        TransferState::Done => "done".to_owned(),
        TransferState::Cancelled => "cancelled".to_owned(),
        TransferState::Failed(why) => format!("failed: {why}"),
        TransferState::Declined(r) => format!("declined: {r:?}"),
    };
    TransferEntry {
        id: s.id.to_string(),
        device: s.peer,
        outgoing: s.direction == Direction::Outgoing,
        items: s.items,
        bytes: s.bytes,
        done_bytes: s.done_bytes,
        state,
        names: s.names,
    }
}

async fn files_request(node: &NodeHandle, files: &FilesHandle, req: Request) -> Response {
    match req {
        Request::Send { device, paths } => {
            let Some(id) = resolve(node, &device) else {
                return Response::Error(format!("no paired device matches {device}"));
            };
            match files
                .send(id, paths.into_iter().map(Into::into).collect())
                .await
            {
                Ok(t) => Response::Transfer { id: t.to_string() },
                Err(e) => Response::Error(e),
            }
        }
        Request::Transfers => {
            Response::Transfers(files.transfers().into_iter().map(transfer_entry).collect())
        }
        Request::CancelTransfer { ref id }
        | Request::AcceptTransfer { ref id }
        | Request::DeclineTransfer { ref id } => {
            let found = files
                .transfers()
                .into_iter()
                .find(|t| t.id.to_string().starts_with(&id.to_lowercase()));
            let Some(t) = found else {
                return Response::Error(format!("no transfer {id}"));
            };
            match req {
                Request::CancelTransfer { .. } => files.cancel(t.id),
                Request::AcceptTransfer { .. } => files.accept(t.id),
                Request::DeclineTransfer { .. } => files.decline(t.id),
                _ => {}
            }
            Response::Ok
        }
        _ => Response::Error("unexpected request".into()),
    }
}

async fn handle_request(
    node: &NodeHandle,
    shutdown: &Notify,
    services: &Services,
    req: Request,
) -> Response {
    match req {
        r @ (Request::Send { .. }
        | Request::Transfers
        | Request::CancelTransfer { .. }
        | Request::AcceptTransfer { .. }
        | Request::DeclineTransfer { .. }) => match &services.files {
            Some(f) => files_request(node, f, r).await,
            None => Response::Error("file transfers are disabled on this device".into()),
        },
        Request::Status => Response::Status(node.status()),
        Request::Devices => {
            let status = node.status();
            let devices = node
                .trust()
                .all()
                .into_iter()
                .map(|t| {
                    let live = status.peers.iter().find(|p| p.id == t.id);
                    DeviceEntry {
                        id: t.id,
                        name: live.map(|p| p.name.clone()).or(t.name),
                        connected: live.is_some(),
                        granted: t.granted.iter().map(|g| g.0).collect(),
                        last_seen: t.last_seen,
                        mac_addrs: t.mac_addrs,
                    }
                })
                .collect();
            Response::Devices(devices)
        }
        Request::Nearby => {
            let trust = node.trust();
            Response::Nearby(
                node.nearby()
                    .into_iter()
                    .map(|d| NearbyEntry {
                        id: d.id,
                        name: d.name,
                        addrs: bridge_discovery::sort_and_filter_peer_addrs(d.addrs),
                        paired: trust.get(&d.id).is_some(),
                    })
                    .collect(),
            )
        }
        Request::Connect { addr, device } => {
            if node.trust().get(&device).is_none() {
                return Response::Error(format!("device {device} is not paired; pair it first"));
            }
            if !node.is_connected(&device)
                && !node.license().allows_peer_count(node.connected_count() + 1)
            {
                return Response::Error(FREE_DEVICE_LIMIT_MSG.to_owned());
            }
            node.dial(addr, device);
            Response::Ok
        }
        Request::OpenPairing => match node.open_pairing().await {
            Ok(i) => Response::PairingInvite {
                code: i.code,
                qr_uri: i.qr_uri,
                expires_secs: i.expires_in.as_secs(),
            },
            Err(e) => Response::Error(e.to_string()),
        },
        Request::ClosePairing => {
            node.close_pairing();
            Response::Ok
        }
        Request::Pair { target, code } => pair(node, target, &code).await,
        Request::Unpair { device } => {
            let Some(id) = resolve(node, &device) else {
                return Response::Error(format!("no paired device matches {device}"));
            };
            node.unpair(id);
            Response::Ok
        }
        Request::SetPermissions { device, granted } => {
            let Some(id) = resolve(node, &device) else {
                return Response::Error(format!("no paired device matches {device}"));
            };
            node.set_permissions(id, granted.into_iter().map(PermissionId).collect());
            Response::Ok
        }
        Request::SetLayout { screens } => match node.set_layout(screens) {
            Ok(()) => Response::Ok,
            Err(e) => Response::Error(e),
        },
        Request::MidiStreams => Response::Midi(
            services
                .midi
                .as_ref()
                .map(|m| {
                    m.streams()
                        .into_iter()
                        .map(|s| MidiStreamEntry {
                            device: s.peer,
                            port: s.port,
                            to_instrument: s.to_instrument,
                            events: s.stats.events,
                            late: s.stats.late,
                            min_transit_us: s.stats.min_transit_us,
                            buffer_us: s.stats.buffer_us,
                        })
                        .collect()
                })
                .unwrap_or_default(),
        ),
        Request::MidiPorts => Response::MidiPorts(
            services
                .midi
                .as_ref()
                .map(|m| {
                    m.list_ports()
                        .into_iter()
                        .map(|(name, is_input, shared)| MidiPortInfo {
                            name,
                            is_input,
                            shared,
                        })
                        .collect()
                })
                .unwrap_or_default(),
        ),
        Request::Events { since } => {
            let (next, events) = services.events.since(since);
            Response::Events { next, events }
        }
        Request::Subscribe => Response::Subscribed,
        Request::Logs { since } => {
            let (next, entries) = services.logs.since(since);
            Response::Logs { next, entries }
        }
        Request::GetSettings => Response::Settings(
            services
                .settings
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
        ),
        Request::UpdateSettings(next) => apply_settings(node, services, next),
        Request::Capabilities => Response::Capabilities(services.caps.clone()),
        Request::SwitchToDevice { device } => {
            let Some(input) = &services.input else {
                return Response::Error("input sharing is disabled on this device".into());
            };
            let target = match device {
                None => None,
                Some(d) => match resolve(node, &d) {
                    Some(id) => Some(id),
                    None => return Response::Error(format!("no paired device matches {d}")),
                },
            };
            input.switch_to(target);
            Response::Ok
        }
        Request::InjectFallback(ev) => {
            let Some(input) = &services.input else {
                return Response::Error("input sharing is disabled on this device".into());
            };
            input.inject_fallback(to_capture_event(ev));
            Response::Ok
        }
        Request::Pause => state(node, StateCommand::Pause),
        Request::Resume => state(node, StateCommand::Resume),
        Request::Leave => state(node, StateCommand::Leave),
        Request::Rejoin => state(node, StateCommand::Rejoin),
        Request::Profiles => {
            let (profiles, current) = node.profiles().await;
            Response::Profiles(
                profiles
                    .into_iter()
                    .map(|p| ProfileEntry {
                        current: current.as_deref() == Some(p.name.as_str()),
                        networks: p.fingerprints.len() as u32,
                        auto_join: p.auto_join,
                        name: p.name,
                    })
                    .collect(),
            )
        }
        Request::SaveProfile { name, auto_join } => {
            match node.save_profile(name, auto_join).await {
                Ok(()) => Response::Ok,
                Err(e) => Response::Error(e),
            }
        }
        Request::ForgetProfile { name } => {
            if node.forget_profile(name.clone()).await {
                Response::Ok
            } else {
                Response::Error(format!("no profile {name}"))
            }
        }
        Request::Shutdown => {
            shutdown.notify_one();
            Response::Ok
        }
        // --- monetization-eng ---
        Request::GetLicense => Response::License(node.license().status()),
        Request::ActivateLicense { key } => match node.license().activate(&key) {
            Ok(status) => Response::License(status),
            Err(e) => Response::Error(e.to_string()),
        },
        Request::ClearLicense => Response::License(node.license().clear()),
        // --- fleet-core ---
        Request::SendControl { device, command } => {
            if !node.license().allows_fleet_control() {
                return Response::Error(
                    "Fleet Control requires Bridge Pro (activate a license in Settings)".into(),
                );
            }
            let Some(control) = &services.control else {
                return Response::Error("fleet control is disabled on this device".into());
            };
            let Some(id) = resolve(node, &device) else {
                return Response::Error(format!("no paired device matches {device}"));
            };
            let cmd = match ControlCommand::try_from(command) {
                Ok(c) => c,
                Err(e) => return Response::Error(e),
            };
            match control.send_command(id, cmd).await {
                Ok(res) => Response::ControlResult(res.into()),
                Err(e) => Response::Error(e),
            }
        }
        Request::WakePeer { device } => {
            if !node.license().allows_fleet_control() {
                return Response::Error(
                    "Wake-on-LAN requires Bridge Pro (activate a license in Settings)".into(),
                );
            }
            let Some(id) = resolve(node, &device) else {
                return Response::Error(format!("no paired device matches {device}"));
            };
            let Some(peer) = node.trust().get(&id) else {
                return Response::Error(format!("no paired device matches {device}"));
            };
            match wol::wake_peer(&peer.mac_addrs, &peer.addrs) {
                Ok(_) => Response::Ok,
                Err(e) => Response::Error(e),
            }
        }
        Request::ClipboardHistory => {
            if !node.license().allows_fleet_control() {
                return Response::ClipboardHistory(Vec::new());
            }
            Response::ClipboardHistory(services.clipboard_history.entries())
        }
        Request::ReplayClipboardHistory { id } => {
            if !node.license().allows_fleet_control() {
                return Response::Error(
                    "Clipboard history requires Bridge Pro (activate a license in Settings)".into(),
                );
            }
            let Some(clip) = &services.clipboard else {
                return Response::Error("clipboard sharing is disabled on this device".into());
            };
            let Some(entry) = services.clipboard_history.get(id) else {
                return Response::Error(format!("no clipboard history entry #{id}"));
            };
            clip.push_text(entry.text);
            Response::Ok
        }
        Request::ClearClipboardHistory => {
            services.clipboard_history.clear();
            Response::Ok
        }
        // --- net-architect ---
        Request::DiagnoseNetwork => {
            let ctx = doctor_context(node, services);
            match tokio::task::spawn_blocking(move || network_doctor::diagnose_network(&ctx)).await
            {
                Ok(diag) => Response::NetworkDiagnosis(diag),
                Err(e) => Response::Error(format!("network diagnosis failed: {e}")),
            }
        }
        Request::RepairWindowsNetwork => {
            let ctx = doctor_context(node, services);
            match tokio::task::spawn_blocking(move || network_doctor::repair_windows_network(&ctx))
                .await
            {
                Ok(res) => Response::RepairResult(res),
                Err(e) => Response::Error(format!("windows network repair failed: {e}")),
            }
        }
        Request::PendingPairingRequests => {
            Response::PendingPairingRequests(node.pending_pairing_requests())
        }
        Request::AcceptPairing { device } => match node.accept_pairing(&device) {
            Ok(_) => Response::Ok,
            Err(e) => Response::Error(e),
        },
        Request::DeclinePairing { device } => match node.decline_pairing(&device) {
            Ok(_) => Response::Ok,
            Err(e) => Response::Error(e),
        },
    }
}

fn doctor_context(node: &NodeHandle, services: &Services) -> network_doctor::DoctorContext {
    let disc = node.discovery_diagnostics();
    network_doctor::DoctorContext {
        quic_port: node.listen_addr().port(),
        advertised_addrs: node.advertised_addrs(),
        mdns_active: disc.mdns_active,
        udp_beacon_active: disc.udp_beacon_active,
        udp_beacon_port: if disc.udp_beacon_port == 0 {
            bridge_discovery::UDP_BEACON_PORT
        } else {
            disc.udp_beacon_port
        },
        caps: services.caps.clone(),
    }
}

fn to_capture_event(ev: FallbackInput) -> CaptureEvent {
    match ev {
        FallbackInput::Motion { dx, dy } => CaptureEvent::Motion { x: 0, y: 0, dx, dy },
        FallbackInput::Key {
            usage,
            down,
            repeat,
        } => CaptureEvent::Key {
            usage: HidUsage(usage),
            down,
            repeat,
        },
        FallbackInput::Button { button, down } => CaptureEvent::Button {
            button: match button {
                0 => MouseButton::Left,
                1 => MouseButton::Middle,
                2 => MouseButton::Right,
                3 => MouseButton::Back,
                _ => MouseButton::Forward,
            },
            down,
        },
        FallbackInput::Wheel { dx, dy } => CaptureEvent::Wheel { dx, dy },
    }
}

fn apply_settings(node: &NodeHandle, services: &Services, mut next: DaemonSettings) -> Response {
    let hotkeys = match config::parse_hotkeys(&next.hotkeys) {
        Ok(h) => h,
        Err(e) => return Response::Error(format!("invalid hotkeys: {e}")),
    };
    next.midi_buffer_ms = next.midi_buffer_ms.min(20);

    let prev_autostart = services
        .settings
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .autostart;
    if next.autostart != prev_autostart {
        let exe = services
            .autostart_exe
            .clone()
            .or_else(|| std::env::current_exe().ok());
        match exe {
            Some(p) => {
                if let Err(e) = autostart::set_enabled(AUTOSTART_ID, &p, next.autostart) {
                    return Response::Error(format!("autostart: {e}"));
                }
            }
            None => return Response::Error("cannot determine daemon executable path".into()),
        }
    }

    if let Some(path) = &services.config_path {
        let cfg = config::DaemonConfig::from_settings(&next);
        if let Err(e) = config::save(path, &cfg) {
            return Response::Error(format!("cannot save config: {e}"));
        }
    }

    node.set_hide_name(next.hide_name);
    if let Some(files) = &services.files {
        files.set_confirm_incoming(next.confirm_incoming_files);
        if !next.download_dir.trim().is_empty() {
            files.set_download_dir(PathBuf::from(&next.download_dir));
        }
    }
    if let Some(input) = &services.input {
        input.set_swap_ctrl_cmd(next.swap_ctrl_cmd);
        input.set_hotkeys(hotkeys);
    }
    if let Some(midi) = &services.midi {
        let allowed = if next.midi_allowed_ports.is_empty() {
            None
        } else {
            Some(
                next.midi_allowed_ports
                    .iter()
                    .cloned()
                    .collect::<HashSet<_>>(),
            )
        };
        midi.update_config(
            JitterConfig {
                buffer_us: u64::from(next.midi_buffer_ms) * 1_000,
                adaptive: next.midi_adaptive,
                ..JitterConfig::default()
            },
            allowed,
        );
    }

    services
        .clipboard_history
        .set_enabled(next.clipboard_history_enabled);
    *services.settings.lock().unwrap_or_else(|p| p.into_inner()) = next;
    Response::Ok
}

fn state(node: &NodeHandle, cmd: StateCommand) -> Response {
    node.set_state(cmd);
    Response::Ok
}

async fn pair(node: &NodeHandle, target: PairTarget, code: &str) -> Response {
    let (addrs, expect, secret): (Vec<SocketAddr>, ExpectedPeer, Option<PairingSecret>) =
        match target {
            PairTarget::Uri(uri) => {
                let Some(p) = parse_pairing_uri(&uri) else {
                    return Response::Error("this is not a Bridge pairing link".into());
                };
                if p.addrs.is_empty() {
                    return Response::Error("the pairing link has no address".into());
                }
                (p.addrs, ExpectedPeer::Device(p.device), Some(p.secret))
            }
            PairTarget::Address(addr) => {
                if code.trim().is_empty() {
                    (vec![addr], ExpectedPeer::Any, None)
                } else {
                    let Some(secret) = PairingSecret::from_code(code) else {
                        return Response::Error("the code must be 6 digits".into());
                    };
                    (vec![addr], ExpectedPeer::Any, Some(secret))
                }
            }
            PairTarget::Nearby(prefix) => {
                let secret = if code.trim().is_empty() {
                    None
                } else {
                    let Some(s) = PairingSecret::from_code(code) else {
                        return Response::Error("the code must be 6 digits".into());
                    };
                    Some(s)
                };
                let matches: Vec<_> = node
                    .nearby()
                    .into_iter()
                    .filter(|d| d.id.to_base32().starts_with(&prefix.to_lowercase()))
                    .collect();
                let [found] = matches.as_slice() else {
                    return Response::Error(format!(
                        "{} nearby devices match {prefix}; use more characters or an address",
                        matches.len()
                    ));
                };
                let sorted = bridge_discovery::sort_and_filter_peer_addrs(found.addrs.clone());
                if sorted.is_empty() {
                    return Response::Error("the device announced no address".into());
                }
                (sorted, ExpectedPeer::Device(found.id), secret)
            }
        };
    let result = match secret {
        Some(secret) => node.pair_addrs(&addrs, expect, secret).await,
        None => node.request_pairing(&addrs, expect).await,
    };
    match result {
        Ok(id) => Response::Paired { device: id },
        Err(e) => Response::Error(e.to_string()),
    }
}

/// Finds a paired device by full id, a unique fingerprint prefix or its name.
fn resolve(node: &NodeHandle, text: &str) -> Option<DeviceId> {
    let text = text.to_lowercase();
    let all = node.trust().all();
    let named: Vec<_> = all
        .iter()
        .filter(|p| p.name.as_deref().is_some_and(|n| n.to_lowercase() == text))
        .collect();
    if let [one] = named.as_slice() {
        return Some(one.id);
    }
    let matches: Vec<_> = all
        .iter()
        .filter(|p| p.id.to_base32().starts_with(&text))
        .collect();
    match matches.as_slice() {
        [one] => Some(one.id),
        _ => None,
    }
}
