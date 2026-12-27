use serde::{Deserialize, Serialize};

/// Snapshot of the daemon's active license or trial status and entitlements.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseStatusDto {
    /// Active tier: `"free"`, `"trial"`, `"pro"`, or `"team"`.
    pub tier: String,
    /// `true` when Pro/Team capabilities are active (`trial`, `pro`, or `team`).
    pub active: bool,
    pub holder: Option<String>,
    pub license_id: Option<String>,
    pub expires_at: Option<u64>,
    pub trial_days_left: u32,
    /// Maximum simultaneous connected devices (`0` = unlimited, `2` on Free).
    pub max_devices: u32,
    pub fleet_control_enabled: bool,
    pub advanced_midi_enabled: bool,
    /// `true` when a signed license was installed but has expired (soft fallback to Free).
    pub expired: bool,
}
