//! Linux implementation of [`DeviceController`]:
//! - Battery from `/sys/class/power_supply/*`
//! - Volume/mute via `wpctl` with `pactl` fallback (short timeout, no shell)
//! - Media via `playerctl` (short timeout, `Unsupported` fallback)
//! - Lock (`loginctl lock-session` / `xdg-screensaver lock`), sleep (`systemctl suspend`),
//!   display off (`xset dpms force off`), `xdg-open` for validated `http://`/`https://` URLs
//! - Local LAN MAC addresses from `/sys/class/net/*/address`

use std::path::Path;
use std::process::{Command, Stdio};

use bridge_protocol::fleet::{ControlCapabilities, MediaAction};

use crate::device_control::{
    CLI_TIMEOUT, ControlError, DeviceController, LocalTelemetry, collect_sysfs_macs,
    parse_pactl_mute, parse_pactl_volume, parse_sysfs_battery_dir, parse_wpctl_volume,
    run_cmd_timeout, validate_open_url,
};

#[derive(Default)]
pub struct LinuxDeviceController;

impl LinuxDeviceController {
    pub fn new() -> Self {
        Self
    }
}

fn read_audio() -> Option<(u8, bool)> {
    if let Ok(out) = run_cmd_timeout(
        "wpctl",
        &["get-volume", "@DEFAULT_AUDIO_SINK@"],
        CLI_TIMEOUT,
    ) && out.status.success()
        && let Some(res) = parse_wpctl_volume(&String::from_utf8_lossy(&out.stdout))
    {
        return Some(res);
    }
    let vol_out =
        run_cmd_timeout("pactl", &["get-sink-volume", "@DEFAULT_SINK@"], CLI_TIMEOUT).ok()?;
    if !vol_out.status.success() {
        return None;
    }
    let vol = parse_pactl_volume(&String::from_utf8_lossy(&vol_out.stdout))?;
    let muted = run_cmd_timeout("pactl", &["get-sink-mute", "@DEFAULT_SINK@"], CLI_TIMEOUT)
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_pactl_mute(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(false);
    Some((vol, muted))
}

impl DeviceController for LinuxDeviceController {
    fn capabilities(&self) -> ControlCapabilities {
        let batt = parse_sysfs_battery_dir(Path::new("/sys/class/power_supply"));
        let has_audio = read_audio().is_some();
        let has_display = std::env::var_os("DISPLAY").is_some();
        ControlCapabilities {
            volume: has_audio,
            media: true,
            lock_screen: true,
            sleep: true,
            display_off: has_display,
            open_url: true,
            ping: true,
            battery: batt.is_some(),
            wake_on_lan: true,
        }
    }

    fn collect_telemetry(&self) -> LocalTelemetry {
        let batt = parse_sysfs_battery_dir(Path::new("/sys/class/power_supply"));
        let (battery_percent, battery_charging) = match batt {
            Some((p, c)) => (Some(p), c),
            None => (None, false),
        };
        let audio = read_audio();
        let (volume, muted) = match audio {
            Some((v, m)) => (Some(v), m),
            None => (None, false),
        };
        let lan_macs = collect_sysfs_macs(Path::new("/sys/class/net"), true);
        let active_network =
            crate::network::current_network().map(|n| format!("{}/{}", n.subnet, n.prefix_len));
        let has_display = std::env::var_os("DISPLAY").is_some();
        let capabilities = ControlCapabilities {
            volume: audio.is_some(),
            media: true,
            lock_screen: true,
            sleep: true,
            display_off: has_display,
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
        let ratio = format!("{:.2}", f32::from(percent) / 100.0);
        if let Ok(out) = run_cmd_timeout(
            "wpctl",
            &["set-volume", "@DEFAULT_AUDIO_SINK@", &ratio],
            CLI_TIMEOUT,
        ) && out.status.success()
        {
            return Ok(());
        }
        let pct_arg = format!("{percent}%");
        let out = run_cmd_timeout(
            "pactl",
            &["set-sink-volume", "@DEFAULT_SINK@", &pct_arg],
            CLI_TIMEOUT,
        )?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Unsupported(
                "neither wpctl nor pactl could set volume".into(),
            ))
        }
    }

    fn set_mute(&self, muted: bool) -> Result<(), ControlError> {
        let flag = if muted { "1" } else { "0" };
        if let Ok(out) = run_cmd_timeout(
            "wpctl",
            &["set-mute", "@DEFAULT_AUDIO_SINK@", flag],
            CLI_TIMEOUT,
        ) && out.status.success()
        {
            return Ok(());
        }
        let out = run_cmd_timeout(
            "pactl",
            &["set-sink-mute", "@DEFAULT_SINK@", flag],
            CLI_TIMEOUT,
        )?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Unsupported(
                "neither wpctl nor pactl could set mute".into(),
            ))
        }
    }

    fn media_action(&self, action: MediaAction) -> Result<(), ControlError> {
        let arg = match action {
            MediaAction::PlayPause => "play-pause",
            MediaAction::Next => "next",
            MediaAction::Prev => "previous",
            MediaAction::Stop => "stop",
        };
        let out = run_cmd_timeout("playerctl", &[arg], CLI_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Unsupported(format!(
                "playerctl {arg} failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )))
        }
    }

    fn lock_screen(&self) -> Result<(), ControlError> {
        if let Ok(out) = run_cmd_timeout("loginctl", &["lock-session"], CLI_TIMEOUT)
            && out.status.success()
        {
            return Ok(());
        }
        let out = run_cmd_timeout("xdg-screensaver", &["lock"], CLI_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Unsupported(
                "screen lock failed via loginctl and xdg-screensaver".into(),
            ))
        }
    }

    fn sleep(&self) -> Result<(), ControlError> {
        let out = run_cmd_timeout("systemctl", &["suspend"], CLI_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Os(
                String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            ))
        }
    }

    fn display_off(&self) -> Result<(), ControlError> {
        if std::env::var_os("DISPLAY").is_none() {
            return Err(ControlError::Unsupported(
                "display_off requires an X11 DISPLAY".into(),
            ));
        }
        let out = run_cmd_timeout("xset", &["dpms", "force", "off"], CLI_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(ControlError::Unsupported(
                "xset dpms force off failed".into(),
            ))
        }
    }

    fn open_url(&self, url: &str) -> Result<(), ControlError> {
        validate_open_url(url)?;
        // Defense in depth: freedesktop `xdg-open` rejects `--` ("unexpected option '--'"),
        // so argument injection is prevented by enforcing `http://`/`https://` and non-dash prefix.
        if url.starts_with('-') {
            return Err(ControlError::InvalidArgument(
                "url must not start with '-'".into(),
            ));
        }
        // `xdg-open` may stay attached to a launched browser on some desktops; spawn
        // directly and reap the child in a background thread to avoid zombie processes.
        let spawn = Command::new("xdg-open")
            .args([url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match spawn {
            Ok(mut child) => {
                let _ = std::thread::Builder::new()
                    .name("bridge-xdg-open-reap".into())
                    .spawn(move || {
                        let _ = child.wait();
                    });
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(ControlError::Unsupported(
                "xdg-open is not installed".into(),
            )),
            Err(e) => Err(ControlError::Os(format!("cannot run xdg-open: {e}"))),
        }
    }
}
