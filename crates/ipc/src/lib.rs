//! Local IPC between `bridged` and its clients (ADR-0011): a named pipe on Windows, a
//! Unix socket elsewhere, frames of `u32 LE length ‖ postcard`. Only the current user
//! can connect.

mod doctor;
mod fleet;
mod license;
mod status;
mod transport;

use std::net::SocketAddr;

use bridge_protocol::DeviceId;
use bridge_protocol::control::ScreenPlacement;
use serde::{Deserialize, Serialize};

pub use doctor::{
    DiagnosticIssue, DiagnosticSeverity, FirewallStatus, IncomingPairRequest, InterfaceDiag,
    NetworkDiagnosis, NetworkProfileKind, RepairResult,
};
pub use fleet::{
    ClipboardHistoryEntry, ClipboardHistoryResponse, ControlCapabilitiesDto, ControlCommandDto,
    ControlResultDto, MediaActionDto, PeerTelemetry,
};
pub use license::LicenseStatusDto;
pub use status::{NodeStatus, PeerStatus};
pub use transport::{IpcClient, IpcError, IpcHandler, IpcServer, default_endpoint};

/// Bumped on any incompatible change of the types below.
pub const IPC_VERSION: u16 = 1;
pub const MAX_IPC_FRAME: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Status,
    /// Paired devices.
    Devices,
    /// Devices announced on the local network.
    Nearby,
    /// Keep a connection to a paired device at a fixed address (manual add by IP).
    Connect {
        addr: SocketAddr,
        device: DeviceId,
    },
    /// Show a code and QR link on this device for two minutes.
    OpenPairing,
    ClosePairing,
    /// Pair with another device whose window is open.
    Pair {
        target: PairTarget,
        code: String,
    },
    /// Forget a device (full id or unique fingerprint prefix).
    Unpair {
        device: String,
    },
    SetPermissions {
        device: String,
        granted: Vec<u16>,
    },
    Shutdown,
    /// Send files and folders to a device (paths on this machine).
    Send {
        device: String,
        paths: Vec<String>,
    },
    Transfers,
    CancelTransfer {
        id: String,
    },
    /// Device state (ARCHITECTURE §4.2).
    Pause,
    Resume,
    Leave,
    Rejoin,
    /// Saved network profiles (ADR-0016).
    Profiles,
    /// Remember the current network as a profile.
    SaveProfile {
        name: String,
        auto_join: bool,
    },
    ForgetProfile {
        name: String,
    },
    /// A new arrangement from the layout editor.
    SetLayout {
        screens: Vec<ScreenPlacement>,
    },
    MidiStreams,
    /// Router events after `since` (where the cursor is), for the UI.
    Events {
        since: u64,
    },
    /// Subscribe to live `UiEvent` stream over the same connection.
    Subscribe,
    /// Recent daemon logs after `since`.
    Logs {
        since: u64,
    },
    GetSettings,
    UpdateSettings(DaemonSettings),
    Capabilities,
    MidiPorts,
    AcceptTransfer {
        id: String,
    },
    DeclineTransfer {
        id: String,
    },
    /// Switch cursor to a device (or back to local when `None`), e.g. Wayland fallback.
    SwitchToDevice {
        device: Option<String>,
    },
    InjectFallback(FallbackInput),
    // --- monetization-eng ---
    GetLicense,
    ActivateLicense {
        key: String,
    },
    ClearLicense,
    // --- fleet-core ---
    SendControl {
        device: String,
        command: ControlCommandDto,
    },
    WakePeer {
        device: String,
    },
    ClipboardHistory,
    ReplayClipboardHistory {
        id: u64,
    },
    ClearClipboardHistory,
    // --- net-architect ---
    DiagnoseNetwork,
    RepairWindowsNetwork,
    PendingPairingRequests,
    AcceptPairing {
        device: String,
    },
    DeclinePairing {
        device: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub level: String,
    pub target: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeySettings {
    pub lock: String,
    pub emergency: String,
    pub goto_prefix: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            lock: "Ctrl+Alt+L".into(),
            emergency: "Ctrl+Alt+Shift+Esc".into(),
            goto_prefix: "Ctrl+Alt+F1..F9".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonSettings {
    pub autostart: bool,
    pub hide_name: bool,
    pub download_dir: String,
    pub confirm_incoming_files: bool,
    pub swap_ctrl_cmd: bool,
    pub midi_buffer_ms: u32,
    pub midi_adaptive: bool,
    pub midi_allowed_ports: Vec<String>,
    pub hotkeys: HotkeySettings,
    pub clipboard_history_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiPortInfo {
    pub name: String,
    pub is_input: bool,
    pub shared: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformCaps {
    pub os: String,
    pub session: String,
    pub input_capture: bool,
    pub input_inject: bool,
    pub clipboard: bool,
    pub drag: bool,
    pub midi: bool,
    pub hotkey_fallback_needed: bool,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FallbackInput {
    Motion {
        dx: i32,
        dy: i32,
    },
    Key {
        usage: u16,
        down: bool,
        repeat: bool,
    },
    Button {
        button: u8,
        down: bool,
    },
    Wheel {
        dx: i32,
        dy: i32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PairTarget {
    /// A nearby device by fingerprint prefix.
    Nearby(String),
    /// Manual add by IP when mDNS does not work on the network.
    Address(SocketAddr),
    /// A scanned or pasted `bridge://pair?...` link (carries its own secret).
    Uri(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceEntry {
    pub id: DeviceId,
    pub name: Option<String>,
    pub connected: bool,
    pub granted: Vec<u16>,
    pub last_seen: Option<u64>,
    pub mac_addrs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearbyEntry {
    pub id: DeviceId,
    pub name: Option<String>,
    pub addrs: Vec<SocketAddr>,
    pub paired: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Ok,
    Status(NodeStatus),
    Devices(Vec<DeviceEntry>),
    Nearby(Vec<NearbyEntry>),
    PairingInvite {
        code: String,
        qr_uri: String,
        expires_secs: u64,
    },
    Paired {
        device: DeviceId,
    },
    Error(String),
    Transfer {
        id: String,
    },
    Transfers(Vec<TransferEntry>),
    Profiles(Vec<ProfileEntry>),
    Midi(Vec<MidiStreamEntry>),
    Events {
        next: u64,
        events: Vec<UiEvent>,
    },
    Subscribed,
    Event(UiEvent),
    Logs {
        next: u64,
        entries: Vec<LogEntry>,
    },
    Settings(DaemonSettings),
    Capabilities(PlatformCaps),
    MidiPorts(Vec<MidiPortInfo>),
    // --- monetization-eng ---
    License(LicenseStatusDto),
    // --- fleet-core ---
    ControlResult(ControlResultDto),
    ClipboardHistory(Vec<ClipboardHistoryEntry>),
    // --- net-architect ---
    NetworkDiagnosis(NetworkDiagnosis),
    RepairResult(RepairResult),
    PendingPairingRequests(Vec<IncomingPairRequest>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MidiStreamEntry {
    pub device: DeviceId,
    pub port: u16,
    pub to_instrument: bool,
    pub events: u64,
    pub late: u64,
    pub min_transit_us: u64,
    pub buffer_us: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiEvent {
    /// The cursor went to this device.
    Entered {
        device: DeviceId,
    },
    /// It came back here.
    Returned,
    /// The cursor is locked to its screen (or free again).
    Locked(bool),
    /// The user shook the mouse on `device`.
    Shake {
        device: DeviceId,
    },
    IncomingTransfer {
        id: String,
        device: DeviceId,
        items: u32,
        bytes: u64,
        names: Vec<String>,
    },
    TransferUpdated(TransferEntry),
    Log(LogEntry),
    StateChanged(bridge_protocol::control::DeviceState),
    // --- fleet-core ---
    PeerPinged {
        device: DeviceId,
    },
    TelemetryUpdated {
        device: DeviceId,
        telemetry: PeerTelemetry,
    },
    // --- net-architect ---
    IncomingPairingRequest(IncomingPairRequest),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub name: String,
    pub networks: u32,
    pub auto_join: bool,
    /// This device is on this profile's network now.
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransferEntry {
    pub id: String,
    pub device: DeviceId,
    pub outgoing: bool,
    pub items: u32,
    pub bytes: u64,
    pub done_bytes: u64,
    /// `running`, `done`, `cancelled`, `failed: …`, `declined: …`.
    pub state: String,
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Frame<T> {
    pub(crate) version: u16,
    pub(crate) id: u64,
    pub(crate) body: T,
}
