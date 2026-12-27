//! macOS implementation of [`DeviceController`]:
//! - Battery via `pmset -g batt` (short timeout, no shell)
//! - Volume/mute via `osascript` with strict integer formatting and short timeout
//! - Media keys via `NSEvent` `SystemDefined` (`NX_KEYTYPE_PLAY/NEXT/PREVIOUS`) posted as `CGEvent`
//! - Lock (`CGSession -suspend` / `pmset displaysleepnow`), sleep (`pmset sleepnow`), `open -- <url>`
//! - Local LAN MAC addresses via `getifaddrs` (`AF_LINK`)

use std::ffi::CStr;

use bridge_protocol::fleet::{ControlCapabilities, MediaAction};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_graphics::{CGEvent, CGEventTapLocation};
use objc2_foundation::NSPoint;

use crate::device_control::{
    CLI_TIMEOUT, ControlError, DeviceController, LocalTelemetry, MAX_REPORTED_MACS,
    is_virtual_iface_name, parse_pmset_batt, run_cmd_timeout, validate_open_url,
};

const NX_SUBTYPE_AUX_CONTROL_BUTTONS: i16 = 8;
const NX_KEYTYPE_PLAY: isize = 16;
const NX_KEYTYPE_NEXT: isize = 17;
const NX_KEYTYPE_PREVIOUS: isize = 18;

#[derive(Default)]
pub struct MacDeviceController;

impl MacDeviceController {
    pub fn new() -> Self {
        Self
    }
}

struct IfAddrsGuard(*mut libc::ifaddrs);

impl Drop for IfAddrsGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: pointer returned by `libc::getifaddrs` and freed once.
            unsafe { libc::freeifaddrs(self.0) };
        }
    }
}

fn read_battery() -> (Option<u8>, bool) {
    let Ok(out) = run_cmd_timeout("pmset", &["-g", "batt"], CLI_TIMEOUT) else {
        return (None, false);
    };
    if !out.status.success() {
        return (None, false);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    match parse_pmset_batt(&text) {
        Some((pct, charging)) => (Some(pct), charging),
        None => (None, false),
    }
}

fn read_audio() -> Option<(u8, bool)> {
    let out = run_cmd_timeout(
        "osascript",
        &[
            "-e",
            "set v to get volume settings\nreturn ((output volume of v) as text) & \",\" & ((output muted of v) as text)",
        ],
        CLI_TIMEOUT,
    )
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (vol_s, mute_s) = text.trim().split_once(',')?;
    let vol: u8 = vol_s.trim().parse().ok()?;
    let muted = mute_s.trim().eq_ignore_ascii_case("true");
    Some((vol.min(100), muted))
}

fn read_lan_macs() -> Vec<[u8; 6]> {
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: valid out-pointer for `libc::getifaddrs`.
    if unsafe { libc::getifaddrs(&mut head) } != 0 || head.is_null() {
        return Vec::new();
    }
    let _guard = IfAddrsGuard(head);
    let mut macs = Vec::new();
    let mut cur = head;
    while !cur.is_null() {
        // SAFETY: linked list remains valid until `_guard` drops.
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;
        if ifa.ifa_name.is_null() || ifa.ifa_addr.is_null() {
            continue;
        }
        let flags = ifa.ifa_flags as i32;
        if (flags & libc::IFF_UP) == 0 || (flags & libc::IFF_LOOPBACK) != 0 {
            continue;
        }
        // SAFETY: `ifa_name` is a NUL-terminated C string from `getifaddrs`.
        let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
            .to_string_lossy()
            .into_owned();
        if is_virtual_iface_name(&name) {
            continue;
        }
        // SAFETY: `ifa_addr` is non-null and its first byte `sa_len` gives the valid byte length.
        let sa = unsafe { &*ifa.ifa_addr };
        if i32::from(sa.sa_family) != libc::AF_LINK {
            continue;
        }
        let sa_len = usize::from(sa.sa_len);
        // SAFETY: `getifaddrs` guarantees `sa_len` bytes are readable at `ifa_addr`.
        let raw = unsafe { std::slice::from_raw_parts(ifa.ifa_addr.cast::<u8>(), sa_len) };
        if let Some(mac) = crate::network::bsd_sockaddr_mac(raw)
            && mac != [0xff; 6]
            && !macs.contains(&mac)
        {
            macs.push(mac);
            if macs.len() >= MAX_REPORTED_MACS {
                break;
            }
        }
    }
    macs
}

fn post_media_key(key_type: isize) -> Result<(), ControlError> {
    for down in [true, false] {
        let flags_bits = if down { 0x0a00usize } else { 0x0b00usize };
        let data1 = (key_type << 16) | (flags_bits as isize);
        let ns_event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::SystemDefined,
            NSPoint { x: 0.0, y: 0.0 },
            NSEventModifierFlags(flags_bits),
            0.0,
            0,
            None,
            NX_SUBTYPE_AUX_CONTROL_BUTTONS,
            data1,
            -1,
        )
        .ok_or_else(|| ControlError::Os("failed to construct NSEvent for media key".into()))?;
        let cg = ns_event
            .CGEvent()
            .ok_or_else(|| ControlError::Os("failed to convert media NSEvent to CGEvent".into()))?;
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&cg));
    }
    Ok(())
}

impl DeviceController for MacDeviceController {
    fn capabilities(&self) -> ControlCapabilities {
        let (batt, _) = read_battery();
        ControlCapabilities {
            volume: true,
            media: true,
            lock_screen: true,
            sleep: true,
            display_off: true,
            open_url: true,
            ping: true,
            battery: batt.is_some(),
            wake_on_lan: true,
        }
    }

    fn collect_telemetry(&self) -> LocalTelemetry {
        let (battery_percent, battery_charging) = read_battery();
        let audio = read_audio();
        let (volume, muted) = match audio {
            Some((v, m)) => (Some(v), m),
            None => (None, false),
        };
        let lan_macs = read_lan_macs();
        let active_network =
            crate::macos::current_network().map(|n| format!("{}/{}", n.subnet, n.prefix_len));
        let capabilities = ControlCapabilities {
            volume: audio.is_some(),
            media: true,
            lock_screen: true,
            sleep: true,
            display_off: true,
            open_url: true,
            ping: true,
            battery: battery_percent.is_some(),
            wake_on_lan: !lan_macs.is_empty(),
        };
        LocalTelemetry {
            battery_percent,
            battery_charging,
            volume,
            muted,
            screen_locked: None,
            active_network,
            lan_macs,
            capabilities,
        }
    }

    fn set_volume(&self, percent: u8) -> Result<(), ControlError> {
        if percent > 100 {
            return Err(ControlError::InvalidArgument(
                "volume must be <= 100".into(),
            ));
        }
        let script = format!("set volume output volume {percent}");
        let out = run_cmd_timeout("osascript", &["-e", &script], CLI_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Os(
                String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            ))
        }
    }

    fn set_mute(&self, muted: bool) -> Result<(), ControlError> {
        let script = if muted {
            "set volume with output muted"
        } else {
            "set volume without output muted"
        };
        let out = run_cmd_timeout("osascript", &["-e", script], CLI_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Os(
                String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            ))
        }
    }

    fn media_action(&self, action: MediaAction) -> Result<(), ControlError> {
        let key_type = match action {
            MediaAction::PlayPause => NX_KEYTYPE_PLAY,
            MediaAction::Next => NX_KEYTYPE_NEXT,
            MediaAction::Prev => NX_KEYTYPE_PREVIOUS,
            MediaAction::Stop => {
                return Err(ControlError::Unsupported(
                    "macOS has no system-wide Stop media key".into(),
                ));
            }
        };
        post_media_key(key_type)
    }

    fn lock_screen(&self) -> Result<(), ControlError> {
        let cgsession =
            "/System/Library/CoreServices/Menu Extras/User.menu/Contents/Resources/CGSession";
        if let Ok(out) = run_cmd_timeout(cgsession, &["-suspend"], CLI_TIMEOUT)
            && out.status.success()
        {
            return Ok(());
        }
        self.display_off()
    }

    fn sleep(&self) -> Result<(), ControlError> {
        let out = run_cmd_timeout("pmset", &["sleepnow"], CLI_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Os("pmset sleepnow failed".into()))
        }
    }

    fn display_off(&self) -> Result<(), ControlError> {
        let out = run_cmd_timeout("pmset", &["displaysleepnow"], CLI_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Os("pmset displaysleepnow failed".into()))
        }
    }

    fn open_url(&self, url: &str) -> Result<(), ControlError> {
        validate_open_url(url)?;
        let out = run_cmd_timeout("open", &["--", url], CLI_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Os(
                String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            ))
        }
    }
}
