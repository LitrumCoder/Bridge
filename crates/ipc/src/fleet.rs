//! IPC DTO types for Fleet Control (telemetry, remote commands) and shared clipboard history.

use bridge_protocol::fleet::{
    ControlCapabilities, ControlCommand, ControlResult, DeviceTelemetry, MediaAction, StateRequest,
};
use bridge_protocol::{BoundedString, DeviceId, Validate};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlCapabilitiesDto {
    pub volume: bool,
    pub media: bool,
    pub lock_screen: bool,
    pub sleep: bool,
    pub display_off: bool,
    pub open_url: bool,
    pub ping: bool,
    pub battery: bool,
    pub wake_on_lan: bool,
}

impl From<ControlCapabilities> for ControlCapabilitiesDto {
    fn from(c: ControlCapabilities) -> Self {
        Self {
            volume: c.volume,
            media: c.media,
            lock_screen: c.lock_screen,
            sleep: c.sleep,
            display_off: c.display_off,
            open_url: c.open_url,
            ping: c.ping,
            battery: c.battery,
            wake_on_lan: c.wake_on_lan,
        }
    }
}

impl From<ControlCapabilitiesDto> for ControlCapabilities {
    fn from(c: ControlCapabilitiesDto) -> Self {
        Self {
            volume: c.volume,
            media: c.media,
            lock_screen: c.lock_screen,
            sleep: c.sleep,
            display_off: c.display_off,
            open_url: c.open_url,
            ping: c.ping,
            battery: c.battery,
            wake_on_lan: c.wake_on_lan,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerTelemetry {
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub volume: Option<u8>,
    pub muted: bool,
    pub screen_locked: Option<bool>,
    pub active_network: Option<String>,
    pub app_version: String,
    pub lan_macs: Vec<String>,
    pub capabilities: ControlCapabilitiesDto,
    pub updated_at_ms: u64,
}

impl PeerTelemetry {
    pub fn from_wire(t: &DeviceTelemetry, updated_at_ms: u64) -> Self {
        Self {
            battery_percent: t.battery_percent,
            battery_charging: t.battery_charging,
            volume: t.volume,
            muted: t.muted,
            screen_locked: t.screen_locked,
            active_network: t.active_network.as_ref().map(|s| s.as_str().to_owned()),
            app_version: t.app_version.as_str().to_owned(),
            lan_macs: t
                .lan_macs
                .iter()
                .map(|m| {
                    format!(
                        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                        m[0], m[1], m[2], m[3], m[4], m[5]
                    )
                })
                .collect(),
            capabilities: t.capabilities.into(),
            updated_at_ms,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaActionDto {
    PlayPause,
    Next,
    Prev,
    Stop,
}

impl From<MediaActionDto> for MediaAction {
    fn from(a: MediaActionDto) -> Self {
        match a {
            MediaActionDto::PlayPause => Self::PlayPause,
            MediaActionDto::Next => Self::Next,
            MediaActionDto::Prev => Self::Prev,
            MediaActionDto::Stop => Self::Stop,
        }
    }
}

impl From<MediaAction> for MediaActionDto {
    fn from(a: MediaAction) -> Self {
        match a {
            MediaAction::PlayPause => Self::PlayPause,
            MediaAction::Next => Self::Next,
            MediaAction::Prev => Self::Prev,
            MediaAction::Stop => Self::Stop,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlCommandDto {
    SetVolume(u8),
    SetMute(bool),
    Media(MediaActionDto),
    LockScreen,
    Sleep,
    DisplayOff,
    OpenUrl(String),
    PingDevice,
    Pause,
    Resume,
}

impl TryFrom<ControlCommandDto> for ControlCommand {
    type Error = String;

    fn try_from(dto: ControlCommandDto) -> Result<Self, Self::Error> {
        let cmd = match dto {
            ControlCommandDto::SetVolume(v) => Self::SetVolume(v),
            ControlCommandDto::SetMute(m) => Self::SetMute(m),
            ControlCommandDto::Media(a) => Self::Media(a.into()),
            ControlCommandDto::LockScreen => Self::LockScreen,
            ControlCommandDto::Sleep => Self::Sleep,
            ControlCommandDto::DisplayOff => Self::DisplayOff,
            ControlCommandDto::OpenUrl(url) => {
                let bounded = BoundedString::new(url)
                    .ok_or_else(|| "url exceeds maximum length".to_owned())?;
                Self::OpenUrl(bounded)
            }
            ControlCommandDto::PingDevice => Self::PingDevice,
            ControlCommandDto::Pause => Self::RequestState(StateRequest::Pause),
            ControlCommandDto::Resume => Self::RequestState(StateRequest::Resume),
        };
        cmd.validate().map_err(|e| e.to_string())?;
        Ok(cmd)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlResultDto {
    pub req_id: u64,
    pub ok: bool,
    pub message: String,
}

impl From<ControlResult> for ControlResultDto {
    fn from(r: ControlResult) -> Self {
        Self {
            req_id: r.req_id,
            ok: r.ok,
            message: r.message.as_str().to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardHistoryEntry {
    pub id: u64,
    pub text: String,
    pub source: Option<DeviceId>,
    pub source_name: String,
    pub timestamp_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardHistoryResponse {
    pub enabled: bool,
    pub entries: Vec<ClipboardHistoryEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_dto_validates_volume_and_url() {
        assert!(ControlCommand::try_from(ControlCommandDto::SetVolume(80)).is_ok());
        assert!(ControlCommand::try_from(ControlCommandDto::SetVolume(101)).is_err());
        assert!(
            ControlCommand::try_from(ControlCommandDto::OpenUrl("https://example.com".into()))
                .is_ok()
        );
        assert!(
            ControlCommand::try_from(ControlCommandDto::OpenUrl("javascript:alert(1)".into()))
                .is_err()
        );
        assert_eq!(
            ControlCommand::try_from(ControlCommandDto::Pause).expect("pause"),
            ControlCommand::RequestState(StateRequest::Pause)
        );
        assert_eq!(
            ControlCommand::try_from(ControlCommandDto::Resume).expect("resume"),
            ControlCommand::RequestState(StateRequest::Resume)
        );
    }
}
