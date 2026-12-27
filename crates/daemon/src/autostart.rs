//! Per-user autostart registration (ADR-0011): Windows HKCU Run, Linux systemd
//! user unit + XDG autostart desktop entry, macOS LaunchAgent.

use std::path::Path;

/// Formats a systemd `--user` service unit for `app_id`.
pub fn render_systemd_unit(app_id: &str, exe: &Path) -> String {
    let exec = exe.to_string_lossy();
    format!(
        "[Unit]\nDescription=Bridge background service ({app_id})\nAfter=graphical-session.target\n\n[Service]\nExecStart=\"{exec}\"\nRestart=on-failure\nRestartSec=2\n\n[Install]\nWantedBy=default.target\n"
    )
}

/// Formats an XDG autostart `.desktop` entry.
pub fn render_desktop_entry(app_id: &str, exe: &Path) -> String {
    let exec = exe.to_string_lossy();
    format!(
        "[Desktop Entry]\nType=Application\nName={app_id}\nExec=\"{exec}\"\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n"
    )
}

/// Formats a macOS LaunchAgent property list.
pub fn render_launchd_plist(label: &str, exe: &Path) -> String {
    let exec = xml_escape(&exe.to_string_lossy());
    let label = xml_escape(label);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{label}</string>\n  <key>ProgramArguments</key>\n  <array>\n    <string>{exec}</string>\n  </array>\n  <key>RunAtLoad</key>\n  <true/>\n  <key>KeepAlive</key>\n  <false/>\n</dict>\n</plist>\n"
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn is_enabled(app_id: &str) -> bool {
    #[cfg(windows)]
    {
        win::is_enabled(app_id)
    }
    #[cfg(target_os = "linux")]
    {
        linux::is_enabled(app_id)
    }
    #[cfg(target_os = "macos")]
    {
        macos::is_enabled(app_id)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = app_id;
        false
    }
}

pub fn set_enabled(app_id: &str, exe: &Path, enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        win::set_enabled(app_id, exe, enabled)
    }
    #[cfg(target_os = "linux")]
    {
        linux::set_enabled(app_id, exe, enabled)
    }
    #[cfg(target_os = "macos")]
    {
        macos::set_enabled(app_id, exe, enabled)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (app_id, exe, enabled);
        Err("autostart is not supported on this OS".into())
    }
}

#[cfg(windows)]
mod win {
    use std::path::Path;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyW,
        RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    };

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub(super) fn is_enabled(app_id: &str) -> bool {
        let subkey = wide(RUN_KEY);
        let name = wide(app_id);
        let mut size = 0u32;
        // SAFETY: `subkey` and `name` are null-terminated UTF-16 strings; null buffer queries existence.
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        };
        rc == 0
    }

    pub(super) fn set_enabled(app_id: &str, exe: &Path, enabled: bool) -> Result<(), String> {
        let subkey = wide(RUN_KEY);
        let name = wide(app_id);
        if enabled {
            let mut key: HKEY = std::ptr::null_mut();
            // SAFETY: null-terminated UTF-16 subkey under HKCU and local `key` out-pointer.
            let rc = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut key) };
            if rc != 0 {
                return Err(format!("RegCreateKeyW failed: {rc}"));
            }
            let cmd = wide(&format!("\"{}\"", exe.display()));
            let bytes = cmd.len() * std::mem::size_of::<u16>();
            // SAFETY: valid open `key`, null-terminated `name` and `cmd` buffer with exact byte size.
            let rc = unsafe {
                RegSetValueExW(
                    key,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    cmd.as_ptr().cast(),
                    bytes as u32,
                )
            };
            // SAFETY: closes handle opened above.
            unsafe { RegCloseKey(key) };
            if rc != 0 {
                return Err(format!("RegSetValueExW failed: {rc}"));
            }
            Ok(())
        } else {
            let mut key: HKEY = std::ptr::null_mut();
            // SAFETY: null-terminated UTF-16 subkey under HKCU and local `key` out-pointer.
            let rc = unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr(),
                    0,
                    KEY_SET_VALUE,
                    &mut key,
                )
            };
            if rc != 0 {
                // Missing Run key means already disabled.
                return Ok(());
            }
            // SAFETY: valid open `key` and null-terminated `name`.
            let rc = unsafe { RegDeleteValueW(key, name.as_ptr()) };
            // SAFETY: closes handle opened above.
            unsafe { RegCloseKey(key) };
            // ERROR_FILE_NOT_FOUND = 2 (already absent).
            if rc != 0 && rc != 2 {
                return Err(format!("RegDeleteValueW failed: {rc}"));
            }
            Ok(())
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};

    fn config_dir() -> Option<PathBuf> {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }

    fn unit_path(app_id: &str) -> Option<PathBuf> {
        Some(
            config_dir()?
                .join("systemd")
                .join("user")
                .join(format!("{app_id}.service")),
        )
    }

    fn desktop_path(app_id: &str) -> Option<PathBuf> {
        Some(
            config_dir()?
                .join("autostart")
                .join(format!("{app_id}.desktop")),
        )
    }

    pub(super) fn is_enabled(app_id: &str) -> bool {
        unit_path(app_id).is_some_and(|p| p.exists())
            || desktop_path(app_id).is_some_and(|p| p.exists())
    }

    pub(super) fn set_enabled(app_id: &str, exe: &Path, enabled: bool) -> Result<(), String> {
        let unit = unit_path(app_id).ok_or("cannot determine XDG_CONFIG_HOME")?;
        let desktop = desktop_path(app_id).ok_or("cannot determine XDG_CONFIG_HOME")?;
        if enabled {
            if let Some(dir) = unit.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&unit, super::render_systemd_unit(app_id, exe))
                .map_err(|e| e.to_string())?;
            let systemd_ok = std::process::Command::new("systemctl")
                .args(["--user", "enable", &format!("{app_id}.service")])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if !systemd_ok {
                if let Some(dir) = desktop.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                std::fs::write(&desktop, super::render_desktop_entry(app_id, exe))
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        } else {
            let _ = std::process::Command::new("systemctl")
                .args(["--user", "disable", &format!("{app_id}.service")])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            let _ = std::fs::remove_file(&unit);
            let _ = std::fs::remove_file(&desktop);
            Ok(())
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::{Path, PathBuf};

    fn label(app_id: &str) -> String {
        format!("app.bridge.{app_id}")
    }

    fn plist_path(app_id: &str) -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("LaunchAgents")
                .join(format!("{}.plist", label(app_id))),
        )
    }

    pub(super) fn is_enabled(app_id: &str) -> bool {
        plist_path(app_id).is_some_and(|p| p.exists())
    }

    pub(super) fn set_enabled(app_id: &str, exe: &Path, enabled: bool) -> Result<(), String> {
        let path = plist_path(app_id).ok_or("cannot determine HOME")?;
        if enabled {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, super::render_launchd_plist(&label(app_id), exe))
                .map_err(|e| e.to_string())
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_unit_desktop_and_plist() {
        let exe = Path::new("/usr/local/bin/bridged");
        let u = render_systemd_unit("bridged", exe);
        assert!(u.contains("ExecStart=\"/usr/local/bin/bridged\""));
        assert!(u.contains("WantedBy=default.target"));

        let d = render_desktop_entry("Bridge", exe);
        assert!(d.contains("Type=Application"));
        assert!(d.contains("Name=Bridge"));

        let p = render_launchd_plist("app.bridge.daemon", exe);
        assert!(p.contains("<string>app.bridge.daemon</string>"));
        assert!(p.contains("<string>/usr/local/bin/bridged</string>"));
    }
}
