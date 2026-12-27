//! Native device telemetry and remote-control primitives (`DeviceController`),
//! URL safety validation, cross-platform CLI parsers, and mock/noop implementations.

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bridge_protocol::fleet::{ControlCapabilities, MediaAction, validate_http_url};

/// Maximum time any external OS helper CLI is allowed to run.
pub const CLI_TIMEOUT: Duration = Duration::from_secs(2);

/// Maximum number of LAN MAC addresses reported in telemetry.
pub const MAX_REPORTED_MACS: usize = bridge_protocol::fleet::MAX_LAN_MACS;

/// Live telemetry snapshot collected from the local OS.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct LocalTelemetry {
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub volume: Option<u8>,
    pub muted: bool,
    pub screen_locked: Option<bool>,
    pub active_network: Option<String>,
    pub lan_macs: Vec<[u8; 6]>,
    pub capabilities: ControlCapabilities,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControlError {
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("os error: {0}")]
    Os(String),
}

/// Validates a URL for `open_url` (strict `http://` or `https://`, no control chars or whitespace).
pub fn validate_open_url(url: &str) -> Result<(), ControlError> {
    validate_http_url(url).map_err(|e| ControlError::InvalidArgument(e.to_string()))
}

/// OS-specific implementation of fleet device telemetry and remote control.
pub trait DeviceController: Send + Sync + 'static {
    fn capabilities(&self) -> ControlCapabilities;
    fn collect_telemetry(&self) -> LocalTelemetry;
    fn set_volume(&self, percent: u8) -> Result<(), ControlError>;
    fn set_mute(&self, muted: bool) -> Result<(), ControlError>;
    fn media_action(&self, action: MediaAction) -> Result<(), ControlError>;
    fn lock_screen(&self) -> Result<(), ControlError>;
    fn sleep(&self) -> Result<(), ControlError>;
    fn display_off(&self) -> Result<(), ControlError>;
    fn open_url(&self, url: &str) -> Result<(), ControlError>;
    fn ping(&self) -> Result<(), ControlError> {
        Ok(())
    }
}

/// Safe fallback controller when no OS backend is available (e.g. Android or unknown OS).
#[derive(Default, Debug)]
pub struct NoopDeviceController;

impl DeviceController for NoopDeviceController {
    fn capabilities(&self) -> ControlCapabilities {
        ControlCapabilities {
            ping: true,
            ..ControlCapabilities::none()
        }
    }

    fn collect_telemetry(&self) -> LocalTelemetry {
        LocalTelemetry {
            capabilities: self.capabilities(),
            ..LocalTelemetry::default()
        }
    }

    fn set_volume(&self, _percent: u8) -> Result<(), ControlError> {
        Err(ControlError::Unsupported(
            "volume control is not available on this OS".into(),
        ))
    }

    fn set_mute(&self, _muted: bool) -> Result<(), ControlError> {
        Err(ControlError::Unsupported(
            "mute control is not available on this OS".into(),
        ))
    }

    fn media_action(&self, _action: MediaAction) -> Result<(), ControlError> {
        Err(ControlError::Unsupported(
            "media control is not available on this OS".into(),
        ))
    }

    fn lock_screen(&self) -> Result<(), ControlError> {
        Err(ControlError::Unsupported(
            "screen lock is not available on this OS".into(),
        ))
    }

    fn sleep(&self) -> Result<(), ControlError> {
        Err(ControlError::Unsupported(
            "sleep is not available on this OS".into(),
        ))
    }

    fn display_off(&self) -> Result<(), ControlError> {
        Err(ControlError::Unsupported(
            "display power control is not available on this OS".into(),
        ))
    }

    fn open_url(&self, url: &str) -> Result<(), ControlError> {
        validate_open_url(url)?;
        Err(ControlError::Unsupported(
            "opening URLs is not available on this OS".into(),
        ))
    }
}

/// Returns the native [`DeviceController`] for this OS.
pub fn native_device_control() -> Arc<dyn DeviceController> {
    #[cfg(windows)]
    {
        Arc::new(crate::windows::WinDeviceController::new())
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(crate::macos::MacDeviceController::new())
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(crate::linux_device_control::LinuxDeviceController::new())
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        Arc::new(NoopDeviceController)
    }
}

/// Runs an external program directly (never via a shell) with a hard timeout (<= 3 s)
/// and null stdin. Kills the child on timeout so no processes leak.
#[allow(dead_code)]
pub(crate) fn run_cmd_timeout(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<Output, ControlError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ControlError::Unsupported(format!("{program} is not installed"))
        } else {
            ControlError::Os(format!("cannot start {program}: {e}"))
        }
    })?;

    let deadline = Instant::now() + timeout.min(Duration::from_secs(3));
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return child
                    .wait_with_output()
                    .map_err(|e| ControlError::Os(format!("{program} output failed: {e}")));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ControlError::Os(format!("{program} timed out")));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ControlError::Os(format!("cannot wait for {program}: {e}")));
            }
        }
    }
}

/// Formats a 6-byte hardware MAC address as lowercase `aa:bb:cc:dd:ee:ff`.
pub fn format_mac(mac: [u8; 6]) -> String {
    format!(
        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
    )
}

/// Parses a colon- or hyphen-separated MAC address, rejecting all-zero and broadcast MACs.
pub fn parse_mac_str(s: &str) -> Option<[u8; 6]> {
    let trimmed = s.trim();
    let sep = if trimmed.contains(':') {
        ':'
    } else if trimmed.contains('-') {
        '-'
    } else {
        return None;
    };
    let parts: Vec<u8> = trimmed
        .split(sep)
        .filter_map(|p| {
            if p.len() == 2 {
                u8::from_str_radix(p, 16).ok()
            } else {
                None
            }
        })
        .collect();
    let mac: [u8; 6] = parts.try_into().ok()?;
    if mac == [0; 6] || mac == [0xff; 6] {
        return None;
    }
    Some(mac)
}

/// Parses `pmset -g batt` output into `(battery_percent, charging)`.
#[allow(dead_code)]
pub(crate) fn parse_pmset_batt(output: &str) -> Option<(u8, bool)> {
    for line in output.lines() {
        let Some(pct_idx) = line.find('%') else {
            continue;
        };
        let prefix = &line[..pct_idx];
        let digits: String = prefix
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let Ok(pct) = digits.parse::<u8>() else {
            continue;
        };
        let lower = line.to_ascii_lowercase();
        let charging = lower.contains("; charging")
            || lower.contains("; charged")
            || lower.contains("ac attached");
        return Some((pct.min(100), charging));
    }
    None
}

/// Parses `wpctl get-volume @DEFAULT_AUDIO_SINK@` output (e.g. `Volume: 0.65 [MUTED]`).
#[allow(dead_code)]
pub(crate) fn parse_wpctl_volume(output: &str) -> Option<(u8, bool)> {
    let muted = output.to_ascii_uppercase().contains("MUTED");
    let token = output
        .split_whitespace()
        .find(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
    let val: f32 = token.parse().ok()?;
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    let pct = (val * 100.0).round().clamp(0.0, 100.0) as u8;
    Some((pct, muted))
}

/// Parses `pactl get-sink-volume @DEFAULT_SINK@` output (first `<N>%`).
#[allow(dead_code)]
pub(crate) fn parse_pactl_volume(output: &str) -> Option<u8> {
    for token in output.split_whitespace() {
        if let Some(num) = token.strip_suffix('%')
            && let Ok(v) = num.parse::<u16>()
        {
            return Some(v.min(100) as u8);
        }
    }
    None
}

/// Parses `pactl get-sink-mute @DEFAULT_SINK@` output (e.g. `Mute: yes`).
#[allow(dead_code)]
pub(crate) fn parse_pactl_mute(output: &str) -> Option<bool> {
    let lower = output.to_ascii_lowercase();
    if lower.contains("yes") {
        Some(true)
    } else if lower.contains("no") {
        Some(false)
    } else {
        None
    }
}

/// Checks if a Linux/macOS interface name belongs to a virtual/loopback/VPN adapter.
#[allow(dead_code)]
pub(crate) fn is_virtual_iface_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "lo"
        || n.starts_with("lo0")
        || n.starts_with("docker")
        || n.starts_with("veth")
        || n.starts_with("br-")
        || n.starts_with("virbr")
        || n.starts_with("tun")
        || n.starts_with("tap")
        || n.starts_with("utun")
        || n.starts_with("wg")
        || n.starts_with("tailscale")
        || n.starts_with("awdl")
        || n.starts_with("llw")
        || n.starts_with("gif")
        || n.starts_with("stf")
        || n.starts_with("anpi")
        || n.starts_with("bridge")
        || n.starts_with("vmnet")
        || n.starts_with("vboxnet")
}

/// Checks if a Windows adapter description/name indicates a virtual or VPN adapter.
#[allow(dead_code)]
pub(crate) fn is_virtual_windows_adapter(desc: &str) -> bool {
    let lower = desc.to_ascii_lowercase();
    [
        "loopback",
        "virtual",
        "hyper-v",
        "vethernet",
        "wsl",
        "wintun",
        "wireguard",
        "tap-windows",
        "tailscale",
        "zerotier",
        "vmware",
        "virtualbox",
        "bluetooth",
        "sing-box",
        "xray",
        "openvpn",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Reads battery percentage and charging state from a Linux sysfs directory
/// (typically `/sys/class/power_supply`).
#[allow(dead_code)]
pub(crate) fn parse_sysfs_battery_dir(power_supply_dir: &Path) -> Option<(u8, bool)> {
    let entries = std::fs::read_dir(power_supply_dir).ok()?;
    let mut names: Vec<_> = entries.filter_map(Result::ok).collect();
    names.sort_by_key(|e| e.file_name());
    for entry in names {
        let dir = entry.path();
        let kind = std::fs::read_to_string(dir.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        let Ok(cap_text) = std::fs::read_to_string(dir.join("capacity")) else {
            continue;
        };
        let Ok(pct) = cap_text.trim().parse::<u8>() else {
            continue;
        };
        let status = std::fs::read_to_string(dir.join("status")).unwrap_or_default();
        let charging = matches!(status.trim(), "Charging" | "Full");
        return Some((pct.min(100), charging));
    }
    None
}

/// Collects non-virtual LAN MAC addresses from a Linux sysfs net directory
/// (typically `/sys/class/net`).
#[allow(dead_code)]
pub(crate) fn collect_sysfs_macs(net_dir: &Path, require_device_link: bool) -> Vec<[u8; 6]> {
    let Ok(entries) = std::fs::read_dir(net_dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<_> = entries.filter_map(Result::ok).collect();
    dirs.sort_by_key(|e| e.file_name());
    let mut out = Vec::new();
    for entry in dirs {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_virtual_iface_name(&name) {
            continue;
        }
        let path = entry.path();
        if require_device_link && !path.join("device").exists() {
            continue;
        }
        let Ok(addr_text) = std::fs::read_to_string(path.join("address")) else {
            continue;
        };
        if let Some(mac) = parse_mac_str(&addr_text)
            && !out.contains(&mac)
        {
            out.push(mac);
            if out.len() >= MAX_REPORTED_MACS {
                break;
            }
        }
    }
    out
}

#[cfg(any(test, feature = "mock"))]
pub use mock_impl::{MockControlAction, MockDeviceController};

#[cfg(any(test, feature = "mock"))]
mod mock_impl {
    use std::sync::{Mutex, MutexGuard};
    use std::time::Duration;

    use tokio::sync::Notify;

    use super::*;

    fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|p| p.into_inner())
    }

    #[derive(Clone, PartialEq, Eq, Debug)]
    pub enum MockControlAction {
        SetVolume(u8),
        SetMute(bool),
        Media(MediaAction),
        LockScreen,
        Sleep,
        DisplayOff,
        OpenUrl(String),
        Ping,
    }

    /// Scriptable [`DeviceController`] for unit and integration tests.
    pub struct MockDeviceController {
        telemetry: Mutex<LocalTelemetry>,
        actions: Mutex<Vec<MockControlAction>>,
        changed: Notify,
    }

    impl Default for MockDeviceController {
        fn default() -> Self {
            Self::new()
        }
    }

    impl MockDeviceController {
        pub fn new() -> Self {
            Self {
                telemetry: Mutex::new(LocalTelemetry {
                    battery_percent: Some(80),
                    battery_charging: false,
                    volume: Some(50),
                    muted: false,
                    screen_locked: Some(false),
                    active_network: Some("MockNet".into()),
                    lan_macs: Vec::new(),
                    capabilities: ControlCapabilities::all(),
                }),
                actions: Mutex::new(Vec::new()),
                changed: Notify::new(),
            }
        }

        pub fn set_telemetry(&self, telemetry: LocalTelemetry) {
            *lock(&self.telemetry) = telemetry;
        }

        pub fn update_telemetry(&self, f: impl FnOnce(&mut LocalTelemetry)) {
            f(&mut lock(&self.telemetry));
        }

        pub fn actions(&self) -> Vec<MockControlAction> {
            lock(&self.actions).clone()
        }

        pub fn clear_actions(&self) {
            lock(&self.actions).clear();
        }

        pub async fn wait_for(
            &self,
            timeout: Duration,
            pred: impl Fn(&[MockControlAction]) -> bool,
        ) -> bool {
            tokio::time::timeout(timeout, async {
                loop {
                    let notified = self.changed.notified();
                    if pred(&lock(&self.actions)) {
                        return;
                    }
                    notified.await;
                }
            })
            .await
            .is_ok()
        }

        fn record(&self, action: MockControlAction) {
            lock(&self.actions).push(action);
            self.changed.notify_waiters();
        }
    }

    impl DeviceController for MockDeviceController {
        fn capabilities(&self) -> ControlCapabilities {
            lock(&self.telemetry).capabilities
        }

        fn collect_telemetry(&self) -> LocalTelemetry {
            lock(&self.telemetry).clone()
        }

        fn set_volume(&self, percent: u8) -> Result<(), ControlError> {
            if percent > 100 {
                return Err(ControlError::InvalidArgument(
                    "volume must be <= 100".into(),
                ));
            }
            lock(&self.telemetry).volume = Some(percent);
            self.record(MockControlAction::SetVolume(percent));
            Ok(())
        }

        fn set_mute(&self, muted: bool) -> Result<(), ControlError> {
            lock(&self.telemetry).muted = muted;
            self.record(MockControlAction::SetMute(muted));
            Ok(())
        }

        fn media_action(&self, action: MediaAction) -> Result<(), ControlError> {
            self.record(MockControlAction::Media(action));
            Ok(())
        }

        fn lock_screen(&self) -> Result<(), ControlError> {
            lock(&self.telemetry).screen_locked = Some(true);
            self.record(MockControlAction::LockScreen);
            Ok(())
        }

        fn sleep(&self) -> Result<(), ControlError> {
            self.record(MockControlAction::Sleep);
            Ok(())
        }

        fn display_off(&self) -> Result<(), ControlError> {
            self.record(MockControlAction::DisplayOff);
            Ok(())
        }

        fn open_url(&self, url: &str) -> Result<(), ControlError> {
            validate_open_url(url)?;
            self.record(MockControlAction::OpenUrl(url.to_owned()));
            Ok(())
        }

        fn ping(&self) -> Result<(), ControlError> {
            self.record(MockControlAction::Ping);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pmset_wpctl_pactl_and_macs() {
        let pmset = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=123)\t92%; charging; 0:25 remaining present: true\n";
        assert_eq!(parse_pmset_batt(pmset), Some((92, true)));
        let pmset_batt = "Now drawing from 'Battery Power'\n -InternalBattery-0\t44%; discharging; 3:10 remaining\n";
        assert_eq!(parse_pmset_batt(pmset_batt), Some((44, false)));
        assert_eq!(parse_pmset_batt("no battery"), None);

        assert_eq!(parse_wpctl_volume("Volume: 0.73"), Some((73, false)));
        assert_eq!(parse_wpctl_volume("Volume: 0.50 [MUTED]"), Some((50, true)));
        assert_eq!(parse_wpctl_volume("Volume: 1.50"), Some((100, false)));
        assert_eq!(parse_wpctl_volume("invalid"), None);

        let pactl_vol = "Volume: front-left: 45875 /  70% / -9.30 dB,   front-right: 45875 /  70%";
        assert_eq!(parse_pactl_volume(pactl_vol), Some(70));
        assert_eq!(parse_pactl_mute("Mute: yes\n"), Some(true));
        assert_eq!(parse_pactl_mute("Mute: no\n"), Some(false));
        assert_eq!(parse_pactl_mute(""), None);

        assert_eq!(
            parse_mac_str("AA:BB:CC:DD:EE:01"),
            Some([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x01])
        );
        assert_eq!(
            parse_mac_str("aa-bb-cc-dd-ee-02"),
            Some([0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x02])
        );
        assert_eq!(parse_mac_str("00:00:00:00:00:00"), None);
        assert_eq!(parse_mac_str("ff:ff:ff:ff:ff:ff"), None);
        assert_eq!(parse_mac_str("not-a-mac"), None);
        assert_eq!(
            format_mac([0x01, 0x23, 0x45, 0x67, 0x89, 0xab]),
            "01:23:45:67:89:ab"
        );
        assert!(is_virtual_iface_name("lo"));
        assert!(is_virtual_iface_name("docker0"));
        assert!(!is_virtual_iface_name("eth0"));
        assert!(!is_virtual_iface_name("en0"));
        assert!(is_virtual_windows_adapter("Wintun Userspace Tunnel"));
        assert!(!is_virtual_windows_adapter("Intel(R) Ethernet Controller"));
    }

    #[test]
    fn sysfs_parsers_read_battery_and_filter_virtual_macs() {
        let dir = std::env::temp_dir().join(format!("bridge-sysfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ps = dir.join("power_supply");
        std::fs::create_dir_all(ps.join("AC")).expect("ac");
        std::fs::write(ps.join("AC/type"), "Mains\n").expect("write");
        std::fs::create_dir_all(ps.join("BAT0")).expect("bat");
        std::fs::write(ps.join("BAT0/type"), "Battery\n").expect("write");
        std::fs::write(ps.join("BAT0/capacity"), "67\n").expect("write");
        std::fs::write(ps.join("BAT0/status"), "Charging\n").expect("write");
        assert_eq!(parse_sysfs_battery_dir(&ps), Some((67, true)));

        let net = dir.join("net");
        for (iface, mac) in [
            ("lo", "00:00:00:00:00:00"),
            ("docker0", "02:42:ac:11:00:01"),
            ("eth0", "aa:bb:cc:dd:ee:10"),
            ("wlan0", "aa:bb:cc:dd:ee:20"),
        ] {
            std::fs::create_dir_all(net.join(iface)).expect("iface");
            std::fs::write(net.join(iface).join("address"), format!("{mac}\n")).expect("addr");
        }
        assert_eq!(
            collect_sysfs_macs(&net, false),
            vec![
                [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x10],
                [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x20],
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mock_and_noop_controllers_enforce_validation() {
        let mock = MockDeviceController::new();
        assert!(mock.set_volume(75).is_ok());
        assert!(mock.set_volume(101).is_err());
        assert!(mock.open_url("https://example.com").is_ok());
        assert!(mock.open_url("javascript:alert(1)").is_err());
        assert!(mock.open_url("file:///etc/passwd").is_err());
        assert_eq!(mock.collect_telemetry().volume, Some(75));

        let noop = NoopDeviceController;
        assert!(noop.ping().is_ok());
        assert!(matches!(
            noop.set_volume(10),
            Err(ControlError::Unsupported(_))
        ));
        assert!(matches!(
            noop.open_url("javascript:x"),
            Err(ControlError::InvalidArgument(_))
        ));
        assert!(matches!(
            noop.open_url("https://example.com"),
            Err(ControlError::Unsupported(_))
        ));
    }

    #[test]
    fn native_device_control_collects_telemetry_without_panicking() {
        let ctrl = native_device_control();
        let t = ctrl.collect_telemetry();
        if let Some(p) = t.battery_percent {
            assert!(p <= 100);
        }
        if let Some(v) = t.volume {
            assert!(v <= 100);
        }
        assert!(t.lan_macs.len() <= MAX_REPORTED_MACS);
    }
}
