//! Network Doctor diagnostics, Windows auto-repair results, and incoming pairing approval DTOs.

use bridge_protocol::DeviceId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    #[default]
    Info,
    Warning,
    Error,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkProfileKind {
    Private,
    Public,
    Domain,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceDiag {
    pub name: String,
    pub ip: String,
    pub prefix_len: Option<u8>,
    /// `"physical_lan"`, `"vpn"`, `"virtual"`, `"link_local"`, or `"loopback"`.
    pub kind: String,
    pub is_up: bool,
    pub is_p2p: bool,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticIssue {
    pub code: String,
    pub severity: DiagnosticSeverity,
    pub title: String,
    pub detail: String,
    pub recommendation: String,
    pub auto_fixable: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallStatus {
    pub checked: bool,
    pub bridged_rule_present: bool,
    pub udp_47800_allowed: bool,
    pub udp_47801_allowed: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkDiagnosis {
    pub os: String,
    pub session: String,
    pub selected_lan_ip: Option<String>,
    pub advertised_addrs: Vec<String>,
    pub interfaces: Vec<InterfaceDiag>,
    pub network_profile: NetworkProfileKind,
    pub firewall: FirewallStatus,
    pub vpn_default_route: bool,
    pub vpn_adapter_names: Vec<String>,
    pub mdns_active: bool,
    pub udp_beacon_active: bool,
    pub udp_beacon_port: u16,
    pub quic_port: u16,
    pub platform_permissions_ok: bool,
    pub platform_permission_detail: String,
    pub issues: Vec<DiagnosticIssue>,
    pub can_auto_repair_windows: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairResult {
    pub ok: bool,
    pub message: String,
    pub actions_taken: Vec<String>,
    pub diagnosis_after: Option<NetworkDiagnosis>,
}

/// Incoming pairing request waiting for explicit user approval with an 8-character SAS code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncomingPairRequest {
    pub device: DeviceId,
    pub fingerprint: String,
    /// 8-character Short Authentication String derived from both devices' TLS identities.
    pub sas: String,
    pub name: String,
    pub platform: String,
    pub addr: Option<String>,
    pub received_at: u64,
    pub expires_secs: u64,
}
