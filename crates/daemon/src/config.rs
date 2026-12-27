//! Persistent daemon configuration (`config.toml` in the data directory) and hotkey parsing.

use std::path::Path;

use bridge_core::input::{Chord, HotkeyAction, Hotkeys, Mods};
use bridge_ipc::{DaemonSettings, HotkeySettings};
use bridge_protocol::input::HidUsage;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonConfig {
    #[serde(default)]
    pub hide_name: bool,
    #[serde(default)]
    pub download_dir: String,
    #[serde(default)]
    pub confirm_incoming_files: bool,
    #[serde(default = "default_true")]
    pub swap_ctrl_cmd: bool,
    #[serde(default = "default_midi_buffer")]
    pub midi_buffer_ms: u32,
    #[serde(default)]
    pub midi_adaptive: bool,
    #[serde(default)]
    pub midi_allowed_ports: Vec<String>,
    #[serde(default)]
    pub hotkeys: HotkeysConfig,
    #[serde(default)]
    pub clipboard_history_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeysConfig {
    #[serde(default = "default_lock")]
    pub lock: String,
    #[serde(default = "default_emergency")]
    pub emergency: String,
    #[serde(default = "default_goto_prefix")]
    pub goto_prefix: String,
}

fn default_true() -> bool {
    true
}

fn default_midi_buffer() -> u32 {
    3
}

fn default_lock() -> String {
    HotkeySettings::default().lock
}

fn default_emergency() -> String {
    HotkeySettings::default().emergency
}

fn default_goto_prefix() -> String {
    HotkeySettings::default().goto_prefix
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        let d = HotkeySettings::default();
        Self {
            lock: d.lock,
            emergency: d.emergency,
            goto_prefix: d.goto_prefix,
        }
    }
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            hide_name: false,
            download_dir: String::new(),
            confirm_incoming_files: false,
            swap_ctrl_cmd: true,
            midi_buffer_ms: 3,
            midi_adaptive: false,
            midi_allowed_ports: Vec::new(),
            hotkeys: HotkeysConfig::default(),
            clipboard_history_enabled: false,
        }
    }
}

impl DaemonConfig {
    pub fn into_settings(self, autostart: bool, fallback_download_dir: &Path) -> DaemonSettings {
        let download_dir = if self.download_dir.is_empty() {
            fallback_download_dir.to_string_lossy().into_owned()
        } else {
            self.download_dir
        };
        DaemonSettings {
            autostart,
            hide_name: self.hide_name,
            download_dir,
            confirm_incoming_files: self.confirm_incoming_files,
            swap_ctrl_cmd: self.swap_ctrl_cmd,
            midi_buffer_ms: self.midi_buffer_ms.min(20),
            midi_adaptive: self.midi_adaptive,
            midi_allowed_ports: self.midi_allowed_ports,
            hotkeys: HotkeySettings {
                lock: self.hotkeys.lock,
                emergency: self.hotkeys.emergency,
                goto_prefix: self.hotkeys.goto_prefix,
            },
            clipboard_history_enabled: self.clipboard_history_enabled,
        }
    }

    pub fn from_settings(s: &DaemonSettings) -> Self {
        Self {
            hide_name: s.hide_name,
            download_dir: s.download_dir.clone(),
            confirm_incoming_files: s.confirm_incoming_files,
            swap_ctrl_cmd: s.swap_ctrl_cmd,
            midi_buffer_ms: s.midi_buffer_ms.min(20),
            midi_adaptive: s.midi_adaptive,
            midi_allowed_ports: s.midi_allowed_ports.clone(),
            hotkeys: HotkeysConfig {
                lock: s.hotkeys.lock.clone(),
                emergency: s.hotkeys.emergency.clone(),
                goto_prefix: s.hotkeys.goto_prefix.clone(),
            },
            clipboard_history_enabled: s.clipboard_history_enabled,
        }
    }
}

pub fn load(path: &Path) -> DaemonConfig {
    let Ok(text) = std::fs::read_to_string(path) else {
        return DaemonConfig::default();
    };
    toml::from_str(&text).unwrap_or_default()
}

pub fn save(path: &Path, cfg: &DaemonConfig) -> std::io::Result<()> {
    let text = toml::to_string_pretty(cfg).map_err(std::io::Error::other)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

fn parse_mods(tokens: &[&str]) -> Result<Mods, String> {
    let mut mods = Mods::default();
    for tok in tokens {
        match tok.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods.ctrl = true,
            "alt" | "option" => mods.alt = true,
            "shift" => mods.shift = true,
            "win" | "cmd" | "super" | "meta" | "gui" => mods.gui = true,
            other => return Err(format!("unknown modifier `{other}`")),
        }
    }
    if mods == Mods::default() {
        return Err("hotkey requires at least one modifier".into());
    }
    Ok(mods)
}

fn parse_key(tok: &str) -> Result<HidUsage, String> {
    let k = tok.trim().to_ascii_lowercase();
    if k.len() == 1 {
        let ch = k.as_bytes()[0];
        if ch.is_ascii_lowercase() {
            return Ok(HidUsage(HidUsage::A.0 + u16::from(ch - b'a')));
        }
        if ch.is_ascii_digit() {
            let code = if ch == b'0' {
                0x27
            } else {
                0x1E + u16::from(ch - b'1')
            };
            return Ok(HidUsage(code));
        }
    }
    match k.as_str() {
        "esc" | "escape" => Ok(HidUsage::ESCAPE),
        "enter" | "return" => Ok(HidUsage::ENTER),
        "space" => Ok(HidUsage::SPACE),
        "tab" => Ok(HidUsage::TAB),
        "backspace" => Ok(HidUsage::BACKSPACE),
        _ if k.starts_with('f') => {
            let n: u16 = k[1..].parse().map_err(|_| format!("unknown key `{tok}`"))?;
            if (1..=12).contains(&n) {
                Ok(HidUsage(HidUsage::F1.0 + (n - 1)))
            } else {
                Err(format!("unsupported function key `{tok}`"))
            }
        }
        _ => Err(format!("unknown key `{tok}`")),
    }
}

pub fn parse_chord(spec: &str) -> Result<Chord, String> {
    let parts: Vec<&str> = spec
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let (key_tok, mod_toks) = parts
        .split_last()
        .ok_or_else(|| "empty hotkey".to_owned())?;
    let mods = parse_mods(mod_toks)?;
    let key = parse_key(key_tok)?;
    Ok(Chord { mods, key })
}

fn parse_goto_mods(spec: &str) -> Result<Mods, String> {
    let parts: Vec<&str> = spec
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("empty goto hotkey prefix".into());
    }
    let mod_toks = if parts
        .last()
        .is_some_and(|last| last.to_ascii_lowercase().starts_with("f1"))
    {
        &parts[..parts.len() - 1]
    } else {
        parts.as_slice()
    };
    parse_mods(mod_toks)
}

pub fn parse_hotkeys(settings: &HotkeySettings) -> Result<Hotkeys, String> {
    let lock = parse_chord(&settings.lock)?;
    let emergency = parse_chord(&settings.emergency)?;
    let goto_mods = parse_goto_mods(&settings.goto_prefix)?;
    let mut bindings = vec![
        (lock, HotkeyAction::ToggleLock),
        (emergency, HotkeyAction::EmergencyLocal),
    ];
    for n in 0..9u16 {
        bindings.push((
            Chord {
                mods: goto_mods,
                key: HidUsage(HidUsage::F1.0 + n),
            },
            HotkeyAction::Goto(usize::from(n)),
        ));
    }
    Ok(Hotkeys { bindings })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_and_hotkey_parsing() {
        let dir = std::env::temp_dir().join(format!("bridge-cfg-{}", std::process::id()));
        let path = dir.join("config.toml");
        let cfg = DaemonConfig {
            hide_name: true,
            download_dir: "/tmp/dl".into(),
            confirm_incoming_files: true,
            swap_ctrl_cmd: false,
            midi_buffer_ms: 6,
            midi_adaptive: true,
            midi_allowed_ports: vec!["Keystation".into()],
            hotkeys: HotkeysConfig {
                lock: "Ctrl+Alt+K".into(),
                emergency: "Ctrl+Alt+Shift+Esc".into(),
                goto_prefix: "Ctrl+Alt+F1..F9".into(),
            },
            clipboard_history_enabled: true,
        };
        save(&path, &cfg).expect("save");
        assert_eq!(load(&path), cfg);
        let _ = std::fs::remove_dir_all(&dir);

        let hk = parse_hotkeys(&HotkeySettings::default()).expect("default hotkeys");
        assert_eq!(
            hk.lookup(Mods::CTRL_ALT, HidUsage::L),
            Some(HotkeyAction::ToggleLock)
        );
        assert_eq!(
            hk.lookup(Mods::CTRL_ALT_SHIFT, HidUsage::ESCAPE),
            Some(HotkeyAction::EmergencyLocal)
        );
        assert_eq!(
            hk.lookup(Mods::CTRL_ALT, HidUsage::F1),
            Some(HotkeyAction::Goto(0))
        );
        assert!(parse_chord("L").is_err());
        assert!(parse_chord("Ctrl+UnknownKey").is_err());
    }
}
