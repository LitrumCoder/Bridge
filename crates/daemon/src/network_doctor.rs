//! Built-in Network Doctor diagnostics and safe Windows auto-repair helper.
//!
//! All non-elevated Windows probe subprocesses run strictly with `CREATE_NO_WINDOW`
//! (`0x0800_0000`) and `Stdio::null()` stdin/stderr so no console window ever flashes.
//! Windows auto-repair uses one single UAC elevation with a strictly hardcoded script
//! (zero user input interpolation).

use std::net::{IpAddr, SocketAddr};

use bridge_discovery::{
    InterfaceKind, LocalInterface, UDP_BEACON_PORT, enumerate_interfaces, select_lan_ipv4s,
};
use bridge_ipc::{
    DiagnosticIssue, DiagnosticSeverity, FirewallStatus, InterfaceDiag, NetworkDiagnosis,
    NetworkProfileKind, PlatformCaps, RepairResult,
};

#[derive(Clone, Debug)]
pub struct DoctorContext {
    pub quic_port: u16,
    pub advertised_addrs: Vec<SocketAddr>,
    pub mdns_active: bool,
    pub udp_beacon_active: bool,
    pub udp_beacon_port: u16,
    pub caps: PlatformCaps,
}

impl Default for DoctorContext {
    fn default() -> Self {
        Self {
            quic_port: 47800,
            advertised_addrs: Vec::new(),
            mdns_active: false,
            udp_beacon_active: false,
            udp_beacon_port: UDP_BEACON_PORT,
            caps: PlatformCaps {
                os: std::env::consts::OS.to_owned(),
                session: std::env::consts::OS.to_owned(),
                ..PlatformCaps::default()
            },
        }
    }
}

/// Runs a full local network, firewall, VPN, discovery, and OS permission diagnosis.
pub fn diagnose_network(ctx: &DoctorContext) -> NetworkDiagnosis {
    let raw_ifaces = enumerate_interfaces();
    let lan_ipv4s = select_lan_ipv4s(&raw_ifaces);
    let selected_lan_ip = lan_ipv4s.first().map(ToString::to_string);

    let mut vpn_adapter_names: Vec<String> = raw_ifaces
        .iter()
        .filter(|i| i.is_up && i.kind == InterfaceKind::Vpn)
        .map(|i| i.name.clone())
        .collect();
    vpn_adapter_names.sort();
    vpn_adapter_names.dedup();

    let interfaces: Vec<InterfaceDiag> = raw_ifaces
        .iter()
        .map(|i| InterfaceDiag {
            name: i.name.clone(),
            ip: i.ip.to_string(),
            prefix_len: i.prefix_len,
            kind: i.kind.as_str().to_owned(),
            is_up: i.is_up,
            is_p2p: i.is_p2p,
            selected: selected_lan_ip
                .as_deref()
                .is_some_and(|sel| i.ip.to_string() == sel),
        })
        .collect();

    let selected_iface_name = raw_ifaces
        .iter()
        .find(|i| {
            selected_lan_ip
                .as_deref()
                .is_some_and(|sel| i.ip.to_string() == sel)
        })
        .map(|i| i.name.clone());

    let vpn_default_route = detect_vpn_default_route(&raw_ifaces);
    let network_profile = detect_network_profile(selected_iface_name.as_deref(), &raw_ifaces);
    let firewall = detect_firewall_status();
    let (platform_permissions_ok, platform_permission_detail) =
        evaluate_platform_permissions(&ctx.caps);

    let advertised_addrs: Vec<String> = if ctx.advertised_addrs.is_empty() {
        lan_ipv4s
            .iter()
            .map(|ip| format!("{ip}:{}", ctx.quic_port))
            .collect()
    } else {
        ctx.advertised_addrs
            .iter()
            .map(ToString::to_string)
            .collect()
    };

    let mut issues = Vec::new();
    if selected_lan_ip.is_none() {
        issues.push(DiagnosticIssue {
            code: "no_lan_interface".into(),
            severity: DiagnosticSeverity::Error,
            title: "No physical LAN IPv4 address detected".into(),
            detail: "Bridge could not find an active Wi-Fi or Ethernet IPv4 address.".into(),
            recommendation: "Connect both devices to the same Wi-Fi or Ethernet network.".into(),
            auto_fixable: false,
        });
    }

    if cfg!(windows) && network_profile == NetworkProfileKind::Public {
        issues.push(DiagnosticIssue {
            code: "windows_public_profile".into(),
            severity: DiagnosticSeverity::Warning,
            title: "Windows network profile is set to Public".into(),
            detail: "Windows Defender Firewall blocks LAN discovery and incoming Bridge connections on Public networks.".into(),
            recommendation: "Switch your Wi-Fi/Ethernet network profile to Private (or run Windows auto-repair).".into(),
            auto_fixable: true,
        });
    }

    if firewall.checked {
        if !firewall.udp_47800_allowed {
            issues.push(DiagnosticIssue {
                code: "firewall_udp_47800_missing".into(),
                severity: DiagnosticSeverity::Warning,
                title: "Windows Firewall rule for QUIC UDP 47800 is missing".into(),
                detail: "Incoming Bridge connections on UDP port 47800 may be blocked by Windows Firewall.".into(),
                recommendation: "Allow UDP port 47800 on Private networks (or run Windows auto-repair).".into(),
                auto_fixable: true,
            });
        }
        if !firewall.udp_47801_allowed {
            issues.push(DiagnosticIssue {
                code: "firewall_udp_47801_missing".into(),
                severity: DiagnosticSeverity::Warning,
                title: "Windows Firewall rule for UDP discovery beacon (47801) is missing".into(),
                detail: "Fallback LAN discovery broadcasts on UDP port 47801 may be blocked."
                    .into(),
                recommendation:
                    "Allow UDP port 47801 on Private networks (or run Windows auto-repair).".into(),
                auto_fixable: true,
            });
        }
        if !firewall.bridged_rule_present {
            issues.push(DiagnosticIssue {
                code: "firewall_bridged_missing".into(),
                severity: DiagnosticSeverity::Warning,
                title: "Windows Firewall rule for bridged.exe is missing".into(),
                detail: "No enabled inbound Private-network allow rule was found for bridged.exe.".into(),
                recommendation: "Allow bridged.exe through Windows Defender Firewall (or run Windows auto-repair).".into(),
                auto_fixable: true,
            });
        }
    }

    if vpn_default_route {
        issues.push(DiagnosticIssue {
            code: "vpn_default_route".into(),
            severity: DiagnosticSeverity::Warning,
            title: "Active VPN captures the default route (0.0.0.0/0)".into(),
            detail: format!(
                "VPN adapter(s) detected: {}. Bridge excludes VPN IPs from pairing links, but full-tunnel VPNs may still block local LAN routing unless LAN bypass is enabled.",
                if vpn_adapter_names.is_empty() {
                    "TUN/VPN".to_owned()
                } else {
                    vpn_adapter_names.join(", ")
                }
            ),
            recommendation: "Enable 'Allow LAN / Bypass local subnets' in your VPN client (xray / sing-box / WireGuard / Tailscale) if peers cannot connect.".into(),
            auto_fixable: false,
        });
    }

    if !ctx.mdns_active && !ctx.udp_beacon_active {
        issues.push(DiagnosticIssue {
            code: "discovery_inactive".into(),
            severity: DiagnosticSeverity::Error,
            title: "Both mDNS and UDP broadcast discovery are inactive".into(),
            detail: "Automatic LAN device discovery is disabled or failed to start.".into(),
            recommendation: "Ensure bridged is not started with --no-mdns and UDP ports 5353/47801 are not blocked.".into(),
            auto_fixable: false,
        });
    } else if !ctx.mdns_active {
        issues.push(DiagnosticIssue {
            code: "mdns_unavailable".into(),
            severity: DiagnosticSeverity::Info,
            title: "mDNS is inactive; using UDP broadcast fallback".into(),
            detail: format!(
                "Devices are still discovered via UDP LAN broadcast beacon on port {}.",
                ctx.udp_beacon_port
            ),
            recommendation: "No action required if devices appear normally.".into(),
            auto_fixable: false,
        });
    } else if !ctx.udp_beacon_active {
        issues.push(DiagnosticIssue {
            code: "udp_beacon_unavailable".into(),
            severity: DiagnosticSeverity::Info,
            title: "UDP broadcast fallback is inactive; using mDNS only".into(),
            detail: format!("Could not bind UDP broadcast port {}.", ctx.udp_beacon_port),
            recommendation: "Check if another process is using UDP port 47801.".into(),
            auto_fixable: false,
        });
    }

    if !platform_permissions_ok {
        let (code, title, rec) = if ctx.caps.os == "macos" {
            (
                "macos_accessibility_missing",
                "macOS Accessibility permission is required",
                "Grant Bridge / bridged access in System Settings -> Privacy & Security -> Accessibility.",
            )
        } else if ctx.caps.session == "wayland" {
            (
                "linux_wayland_portal",
                "Wayland InputCapture / RemoteDesktop portal is limited",
                "Ensure xdg-desktop-portal (GNOME/KDE/Hyprland) is installed and grant remote input permission, or switch to an X11 session.",
            )
        } else {
            (
                "platform_input_unavailable",
                "Local mouse/keyboard sharing is unavailable",
                "Review daemon logs for platform capture/injection errors.",
            )
        };
        issues.push(DiagnosticIssue {
            code: code.into(),
            severity: DiagnosticSeverity::Warning,
            title: title.into(),
            detail: platform_permission_detail.clone(),
            recommendation: rec.into(),
            auto_fixable: false,
        });
    }

    let can_auto_repair_windows = cfg!(windows) && issues.iter().any(|i| i.auto_fixable);

    NetworkDiagnosis {
        os: if ctx.caps.os.is_empty() {
            std::env::consts::OS.to_owned()
        } else {
            ctx.caps.os.clone()
        },
        session: ctx.caps.session.clone(),
        selected_lan_ip,
        advertised_addrs,
        interfaces,
        network_profile,
        firewall,
        vpn_default_route,
        vpn_adapter_names,
        mdns_active: ctx.mdns_active,
        udp_beacon_active: ctx.udp_beacon_active,
        udp_beacon_port: ctx.udp_beacon_port,
        quic_port: ctx.quic_port,
        platform_permissions_ok,
        platform_permission_detail,
        issues,
        can_auto_repair_windows,
    }
}

fn evaluate_platform_permissions(caps: &PlatformCaps) -> (bool, String) {
    if caps.input_capture && caps.input_inject && !caps.hotkey_fallback_needed {
        return (
            true,
            format!(
                "{}/{} input capture & injection active",
                caps.os, caps.session
            ),
        );
    }
    if caps.os == "macos" {
        return (
            false,
            if caps.notes.is_empty() {
                "Accessibility permission not granted".into()
            } else {
                caps.notes.join("; ")
            },
        );
    }
    if caps.session == "wayland" {
        return (
            false,
            if caps.notes.is_empty() {
                "Wayland session running in hotkey-fallback mode".into()
            } else {
                caps.notes.join("; ")
            },
        );
    }
    if !caps.notes.is_empty() {
        return (false, caps.notes.join("; "));
    }
    (true, format!("{}/{} ok", caps.os, caps.session))
}

/// Pure parser for Linux `/proc/net/route` default route interface name.
pub fn parse_linux_default_route_iface(route_table: &str) -> Option<String> {
    let mut best: Option<(&str, u32)> = None;
    for line in route_table.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 8 {
            continue;
        }
        let flags = u32::from_str_radix(cols[3], 16).unwrap_or(0);
        let metric = cols[6].parse::<u32>().unwrap_or(u32::MAX);
        // Destination 0.0.0.0, Mask 0.0.0.0, RTF_UP (0x1).
        if cols[1] == "00000000"
            && cols[7] == "00000000"
            && (flags & 0x1) != 0
            && best.is_none_or(|(_, m)| metric < m)
        {
            best = Some((cols[0], metric));
        }
    }
    best.map(|(iface, _)| iface.to_owned())
}

fn detect_vpn_default_route(ifaces: &[LocalInterface]) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::NetworkManagement::IpHelper::{GetBestRoute, MIB_IPFORWARDROW};
        // SAFETY: MIB_IPFORWARDROW is a plain C struct of integers.
        let mut route: MIB_IPFORWARDROW = unsafe { std::mem::zeroed() };
        // SAFETY: out-pointer to stack local; 8.8.8.8 only queries the routing table.
        if unsafe { GetBestRoute(u32::from_ne_bytes([8, 8, 8, 8]), 0, &mut route) } == 0 {
            let idx = route.dwForwardIfIndex;
            if let Some(iface) = ifaces.iter().find(|i| i.index == Some(idx)) {
                return iface.kind == InterfaceKind::Vpn || iface.is_p2p;
            }
        }
        false
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/net/route")
            && let Some(iface_name) = parse_linux_default_route_iface(&text)
        {
            if let Some(iface) = ifaces.iter().find(|i| i.name == iface_name) {
                return iface.kind == InterfaceKind::Vpn || iface.is_p2p;
            }
            return bridge_discovery::classify_interface(
                &iface_name,
                IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 1)),
                false,
            ) == InterfaceKind::Vpn;
        }
        false
    }
    #[cfg(target_os = "macos")]
    {
        ifaces.iter().any(|i| {
            i.is_up
                && i.kind == InterfaceKind::Vpn
                && matches!(i.ip, IpAddr::V4(v4) if !v4.is_link_local() && !v4.is_loopback())
        })
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = ifaces;
        false
    }
}

/// Pure parser for Windows `Get-NetConnectionProfile` JSON output.
pub fn parse_windows_net_profiles(
    json_text: &str,
    preferred_alias: Option<&str>,
    ifaces: &[LocalInterface],
) -> NetworkProfileKind {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_text.trim()) else {
        return NetworkProfileKind::Unknown;
    };
    let entries: Vec<&serde_json::Value> = match &val {
        serde_json::Value::Array(arr) => arr.iter().collect(),
        obj @ serde_json::Value::Object(_) => vec![obj],
        _ => return NetworkProfileKind::Unknown,
    };

    let map_cat = |v: &serde_json::Value| -> NetworkProfileKind {
        match v.get("NetworkCategory") {
            Some(serde_json::Value::Number(n)) => match n.as_u64() {
                Some(0) => NetworkProfileKind::Public,
                Some(1) => NetworkProfileKind::Private,
                Some(2) => NetworkProfileKind::Domain,
                _ => NetworkProfileKind::Unknown,
            },
            Some(serde_json::Value::String(s)) => match s.to_ascii_lowercase().as_str() {
                "public" => NetworkProfileKind::Public,
                "private" => NetworkProfileKind::Private,
                "domainauthenticated" | "domain" => NetworkProfileKind::Domain,
                _ => NetworkProfileKind::Unknown,
            },
            _ => NetworkProfileKind::Unknown,
        }
    };

    // 1. Exact match on the selected physical LAN interface alias.
    if let Some(alias) = preferred_alias
        && let Some(found) = entries.iter().find(|e| {
            e.get("InterfaceAlias")
                .and_then(|v| v.as_str())
                .is_some_and(|a| a.eq_ignore_ascii_case(alias))
        })
    {
        return map_cat(found);
    }

    // 2. Match any physical LAN interface profile (ignoring VPN/virtual profiles).
    for e in &entries {
        let alias = e
            .get("InterfaceAlias")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let is_physical = ifaces
            .iter()
            .find(|i| i.name.eq_ignore_ascii_case(alias))
            .map(|i| i.kind == InterfaceKind::PhysicalLan)
            .unwrap_or_else(|| {
                bridge_discovery::classify_interface(
                    alias,
                    IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 1)),
                    false,
                ) == InterfaceKind::PhysicalLan
            });
        if is_physical {
            return map_cat(e);
        }
    }

    entries
        .first()
        .map(|e| map_cat(e))
        .unwrap_or(NetworkProfileKind::Unknown)
}

/// Pure parser for Windows `Get-NetFirewallRule` JSON output.
pub fn parse_windows_firewall_rules(json_text: &str) -> FirewallStatus {
    let trimmed = json_text.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return FirewallStatus {
            checked: true,
            bridged_rule_present: false,
            udp_47800_allowed: false,
            udp_47801_allowed: false,
            detail: "No enabled inbound allow rules found for Bridge".into(),
        };
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return FirewallStatus {
            checked: false,
            detail: "Could not parse Windows Firewall rule output".into(),
            ..FirewallStatus::default()
        };
    };
    let entries: Vec<&serde_json::Value> = match &val {
        serde_json::Value::Array(arr) => arr.iter().collect(),
        obj @ serde_json::Value::Object(_) => vec![obj],
        _ => Vec::new(),
    };

    let mut bridged = false;
    let mut udp_47800 = false;
    let mut udp_47801 = false;
    let mut matched_names = Vec::new();

    for e in entries {
        let name = e
            .get("DisplayName")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let lower = name.to_ascii_lowercase();
        let mut relevant = false;
        if lower.contains("47800") {
            udp_47800 = true;
            relevant = true;
        }
        if lower.contains("47801") {
            udp_47801 = true;
            relevant = true;
        }
        if lower.contains("bridge daemon") || lower.contains("bridged") {
            bridged = true;
            relevant = true;
        }
        if relevant && !name.is_empty() && !matched_names.iter().any(|n| n == name) {
            matched_names.push(name.to_owned());
        }
    }

    let detail = if matched_names.is_empty() {
        "No matching Bridge inbound allow rules found".into()
    } else {
        format!("Active rules: {}", matched_names.join(", "))
    };

    FirewallStatus {
        checked: true,
        bridged_rule_present: bridged,
        udp_47800_allowed: udp_47800,
        udp_47801_allowed: udp_47801,
        detail,
    }
}

fn detect_network_profile(
    selected_iface_name: Option<&str>,
    ifaces: &[LocalInterface],
) -> NetworkProfileKind {
    #[cfg(windows)]
    {
        const SCRIPT: &str = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;\
            $p=@(Get-NetConnectionProfile -ErrorAction SilentlyContinue|Select-Object InterfaceAlias,InterfaceIndex,NetworkCategory);\
            ConvertTo-Json -InputObject $p -Compress";
        match run_hidden_powershell(SCRIPT, std::time::Duration::from_secs(4)) {
            Ok(out) => parse_windows_net_profiles(&out, selected_iface_name, ifaces),
            Err(_) => NetworkProfileKind::Unknown,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (selected_iface_name, ifaces);
        NetworkProfileKind::Unknown
    }
}

fn detect_firewall_status() -> FirewallStatus {
    #[cfg(windows)]
    {
        const SCRIPT: &str = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;\
            $r=@(Get-NetFirewallRule -Direction Inbound -Enabled True -Action Allow -ErrorAction SilentlyContinue\
            |Where-Object{$_.DisplayName -like '*Bridge*' -or $_.DisplayName -like '*bridged*'}\
            |Select-Object DisplayName,Profile);\
            ConvertTo-Json -InputObject $r -Compress";
        match run_hidden_powershell(SCRIPT, std::time::Duration::from_secs(5)) {
            Ok(out) => parse_windows_firewall_rules(&out),
            Err(e) => FirewallStatus {
                checked: false,
                detail: format!("Windows Firewall query failed: {e}"),
                ..FirewallStatus::default()
            },
        }
    }
    #[cfg(not(windows))]
    {
        FirewallStatus {
            checked: false,
            detail: "Windows Defender Firewall check applies only on Windows".into(),
            ..FirewallStatus::default()
        }
    }
}

/// Strictly hardcoded Windows elevated auto-repair PowerShell script.
/// ZERO dynamic user input is ever interpolated into this script.
/// Invokes `netsh.exe` via its absolute `%SystemRoot%\System32` path to prevent PATH hijacking.
pub const WINDOWS_REPAIR_SCRIPT: &str = "\
$ErrorActionPreference = 'SilentlyContinue'\n\
$netsh = Join-Path $env:SystemRoot 'System32\\netsh.exe'\n\
$skip = 'xray|sing-box|singbox|wintun|wireguard|tailscale|vethernet|wsl|docker|hyper-v|vmware|virtualbox|utun|tun|tap|vpn|zerotier|openvpn'\n\
Get-NetConnectionProfile | Where-Object { $_.NetworkCategory -eq 'Public' -and ($_.InterfaceAlias -notmatch $skip) } | Set-NetConnectionProfile -NetworkCategory Private\n\
& $netsh advfirewall firewall delete rule name=\"Bridge (QUIC UDP 47800)\" | Out-Null\n\
& $netsh advfirewall firewall delete rule name=\"Bridge (Discovery UDP 47801)\" | Out-Null\n\
& $netsh advfirewall firewall add rule name=\"Bridge (QUIC UDP 47800)\" dir=in action=allow protocol=UDP localport=47800 profile=private enable=yes | Out-Null\n\
& $netsh advfirewall firewall add rule name=\"Bridge (Discovery UDP 47801)\" dir=in action=allow protocol=UDP localport=47801 profile=private enable=yes | Out-Null\n\
$proc = Get-Process -Name bridged -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Path\n\
if ($proc -and (Test-Path -LiteralPath $proc) -and ($proc.ToLower().EndsWith('\\bridged.exe'))) {\n\
  & $netsh advfirewall firewall delete rule name=\"Bridge Daemon (Private)\" | Out-Null\n\
  & $netsh advfirewall firewall add rule name=\"Bridge Daemon (Private)\" dir=in action=allow program=\"$proc\" profile=private enable=yes | Out-Null\n\
}\n\
exit 0\n";

/// Returns the absolute path to Windows PowerShell inside `%SystemRoot%\System32`
/// so neither non-elevated probes nor UAC `runas` can be hijacked via `PATH` or CWD.
#[cfg(any(windows, test))]
pub(crate) fn windows_powershell_path() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    root.join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

/// Encodes a PowerShell script as UTF-16LE standard Base64 for `-EncodedCommand`.
pub fn encode_powershell_utf16le_base64(script: &str) -> String {
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    base64_standard_encode(&bytes)
}

fn base64_standard_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(windows)]
fn run_hidden_powershell(script: &str, timeout: std::time::Duration) -> Result<String, String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const MAX_PROBE_OUTPUT_BYTES: u64 = 1024 * 1024;
    let encoded = encode_powershell_utf16le_base64(script);
    let ps_exe = windows_powershell_path();
    let mut child = Command::new(&ps_exe)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("cannot spawn powershell.exe: {e}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "missing stdout pipe".to_owned())?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(MAX_PROBE_OUTPUT_BYTES).read_to_end(&mut buf);
        buf
    });

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => {
                let bytes = reader.join().unwrap_or_default();
                return Ok(String::from_utf8_lossy(&bytes).into_owned());
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader.join();
                    return Err("powershell probe timed out".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = reader.join();
                return Err(format!("wait failed: {e}"));
            }
        }
    }
}

/// Runs a single UAC-elevated repair on Windows with strictly hardcoded arguments:
/// switches active physical Wi-Fi/Ethernet profiles from Public to Private and installs
/// Windows Defender Firewall allow rules for `bridged.exe` and UDP `47800`/`47801`.
pub fn repair_windows_network(ctx: &DoctorContext) -> RepairResult {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
        use windows_sys::Win32::UI::Shell::{
            SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

        fn wide(s: &str) -> Vec<u16> {
            s.encode_utf16().chain([0]).collect()
        }

        let encoded = encode_powershell_utf16le_base64(WINDOWS_REPAIR_SCRIPT);
        let params = format!(
            "-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -EncodedCommand {encoded}"
        );
        let ps_path = windows_powershell_path();
        let verb_w = wide("runas");
        let file_w = wide(&ps_path.to_string_lossy());
        let params_w = wide(&params);

        // SAFETY: SHELLEXECUTEINFOW is a plain C struct; pointers stay valid for the call.
        let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOCLOSEPROCESS;
        sei.lpVerb = verb_w.as_ptr();
        sei.lpFile = file_w.as_ptr();
        sei.lpParameters = params_w.as_ptr();
        sei.nShow = SW_HIDE;

        // SAFETY: all wide strings outlive `ShellExecuteExW`.
        let launched = unsafe { ShellExecuteExW(&mut sei) };
        if launched == 0 {
            let err = std::io::Error::last_os_error();
            return RepairResult {
                ok: false,
                message: format!("UAC elevation cancelled or failed: {err}"),
                actions_taken: Vec::new(),
                diagnosis_after: Some(diagnose_network(ctx)),
            };
        }

        let mut exit_code = 0u32;
        if !sei.hProcess.is_null() {
            // SAFETY: valid process handle returned by ShellExecuteExW with SEE_MASK_NOCLOSEPROCESS.
            let wait = unsafe { WaitForSingleObject(sei.hProcess, 30_000) };
            if wait == WAIT_OBJECT_0 {
                // SAFETY: valid process handle and local out-pointer.
                let _ = unsafe { GetExitCodeProcess(sei.hProcess, &mut exit_code) };
            } else {
                exit_code = 1;
            }
            // SAFETY: close the handle we own.
            unsafe { CloseHandle(sei.hProcess) };
        }

        let diag = diagnose_network(ctx);
        let ok = exit_code == 0;
        RepairResult {
            ok,
            message: if ok {
                "Windows network profile and firewall rules updated.".into()
            } else {
                format!("Repair command exited with code {exit_code}.")
            },
            actions_taken: vec![
                "Set physical LAN network profile(s) from Public to Private".into(),
                "Added Windows Firewall inbound UDP 47800 (QUIC) rule".into(),
                "Added Windows Firewall inbound UDP 47801 (Discovery) rule".into(),
                "Ensured Windows Firewall inbound rule for bridged.exe".into(),
            ],
            diagnosis_after: Some(diag),
        }
    }
    #[cfg(not(windows))]
    {
        RepairResult {
            ok: false,
            message: "Automatic Windows network repair is only supported on Windows.".into(),
            actions_taken: Vec::new(),
            diagnosis_after: Some(diagnose_network(ctx)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn parses_windows_connection_profiles_excluding_vpn() {
        let ifaces = vec![
            LocalInterface {
                name: "Беспроводная сеть".into(),
                ip: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)),
                netmask: None,
                prefix_len: Some(24),
                broadcast_v4: None,
                index: Some(2),
                is_up: true,
                is_p2p: false,
                kind: InterfaceKind::PhysicalLan,
            },
            LocalInterface {
                name: "happ-xray".into(),
                ip: IpAddr::V4(Ipv4Addr::new(172, 19, 0, 1)),
                netmask: None,
                prefix_len: Some(30),
                broadcast_v4: None,
                index: Some(30),
                is_up: true,
                is_p2p: true,
                kind: InterfaceKind::Vpn,
            },
        ];

        let json = r#"[{"InterfaceAlias":"happ-xray","InterfaceIndex":30,"NetworkCategory":0},{"InterfaceAlias":"Беспроводная сеть","InterfaceIndex":2,"NetworkCategory":1}]"#;
        assert_eq!(
            parse_windows_net_profiles(json, Some("Беспроводная сеть"), &ifaces),
            NetworkProfileKind::Private
        );
        assert_eq!(
            parse_windows_net_profiles(json, None, &ifaces),
            NetworkProfileKind::Private
        );

        let public_single = r#"{"InterfaceAlias":"Wi-Fi","InterfaceIndex":4,"NetworkCategory":0}"#;
        assert_eq!(
            parse_windows_net_profiles(public_single, Some("Wi-Fi"), &[]),
            NetworkProfileKind::Public
        );
    }

    #[test]
    fn parses_windows_firewall_rules_for_both_ports_and_daemon() {
        let json = r#"[
            {"DisplayName":"Bridge (QUIC UDP 47800)","Profile":2},
            {"DisplayName":"Bridge (Discovery UDP 47801)","Profile":2},
            {"DisplayName":"Bridge Daemon (Private)","Profile":2}
        ]"#;
        let fw = parse_windows_firewall_rules(json);
        assert!(fw.checked);
        assert!(fw.udp_47800_allowed);
        assert!(fw.udp_47801_allowed);
        assert!(fw.bridged_rule_present);

        let missing_47801 = r#"[{"DisplayName":"Bridge (QUIC UDP 47800)","Profile":2}]"#;
        let fw2 = parse_windows_firewall_rules(missing_47801);
        assert!(fw2.udp_47800_allowed);
        assert!(!fw2.udp_47801_allowed);
        assert!(!fw2.bridged_rule_present);
    }

    #[test]
    fn parses_linux_default_route_for_vpn_detection() {
        let table = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n\
tun0\t00000000\t0100080A\t0003\t0\t0\t50\t00000000\t0\t0\t0\n\
wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n";
        assert_eq!(
            parse_linux_default_route_iface(table).as_deref(),
            Some("tun0")
        );
    }

    #[test]
    fn repair_script_encodes_cleanly_with_hardcoded_rules() {
        assert!(WINDOWS_REPAIR_SCRIPT.contains("localport=47800"));
        assert!(WINDOWS_REPAIR_SCRIPT.contains("localport=47801"));
        assert!(WINDOWS_REPAIR_SCRIPT.contains("System32\\netsh.exe"));
        assert!(
            WINDOWS_REPAIR_SCRIPT.contains("Set-NetConnectionProfile -NetworkCategory Private")
        );
        let ps = windows_powershell_path();
        assert!(
            ps.to_string_lossy()
                .to_ascii_lowercase()
                .ends_with("powershell.exe")
        );
        assert!(ps.to_string_lossy().contains("System32"));
        let b64 = encode_powershell_utf16le_base64("Write-Host hi");
        assert!(!b64.is_empty());
        assert_eq!(b64.len() % 4, 0);
    }

    #[test]
    fn diagnose_network_does_not_panic_on_host() {
        let diag = diagnose_network(&DoctorContext::default());
        assert!(!diag.os.is_empty());
    }
}
