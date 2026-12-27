//! Fleet control and device telemetry messages (`FeatureId::CONTROL`).
//!
//! Carried on `ChannelClass::Control`. Telemetry is broadcast periodically and on
//! significant local changes; remote commands carry a `req_id` and always receive a
//! `ControlResult` reply.

use serde::{Deserialize, Serialize};

use crate::{
    BoundedString, BoundedVec, DecodeError, EncodeError, Envelope, EnvelopeRef, FeatureId,
    Validate, decode_payload, encode_payload,
};

pub const MAX_NETWORK_NAME_LEN: usize = 128;
pub const MAX_APP_VERSION_LEN: usize = 32;
pub const MAX_LAN_MACS: usize = 8;
pub const MAX_URL_LEN: usize = 2048;
pub const MAX_RESULT_MSG_LEN: usize = 256;

/// What remote-control and telemetry features a device supports on its OS.
#[derive(Clone, Copy, PartialEq, Eq, Default, Hash, Debug, Serialize, Deserialize)]
pub struct ControlCapabilities {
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

impl ControlCapabilities {
    pub const fn none() -> Self {
        Self {
            volume: false,
            media: false,
            lock_screen: false,
            sleep: false,
            display_off: false,
            open_url: false,
            ping: false,
            battery: false,
            wake_on_lan: false,
        }
    }

    pub const fn all() -> Self {
        Self {
            volume: true,
            media: true,
            lock_screen: true,
            sleep: true,
            display_off: true,
            open_url: true,
            ping: true,
            battery: true,
            wake_on_lan: true,
        }
    }
}

/// Snapshot of a peer's live system status and LAN hardware addresses.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DeviceTelemetry {
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub volume: Option<u8>,
    pub muted: bool,
    pub screen_locked: Option<bool>,
    pub active_network: Option<BoundedString<MAX_NETWORK_NAME_LEN>>,
    pub app_version: BoundedString<MAX_APP_VERSION_LEN>,
    pub lan_macs: BoundedVec<[u8; 6], MAX_LAN_MACS>,
    pub capabilities: ControlCapabilities,
}

/// Media playback transport key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum MediaAction {
    PlayPause,
    Next,
    Prev,
    Stop,
}

/// Request for a peer to pause or resume participation in the group.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum StateRequest {
    Pause,
    Resume,
}

/// Remote action directed at a peer (requires `PermissionId::CONTROL`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ControlCommand {
    SetVolume(u8),
    SetMute(bool),
    Media(MediaAction),
    LockScreen,
    Sleep,
    DisplayOff,
    OpenUrl(BoundedString<MAX_URL_LEN>),
    PingDevice,
    RequestState(StateRequest),
}

/// Reply to a [`ControlCommand`] carrying the caller's `req_id`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ControlResult {
    pub req_id: u64,
    pub ok: bool,
    pub message: BoundedString<MAX_RESULT_MSG_LEN>,
}

/// Wire payload wrapper for [`FleetMessage::Command`].
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
struct CommandWire {
    req_id: u64,
    command: ControlCommand,
}

/// Message set for [`FeatureId::CONTROL`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FleetMessage {
    Telemetry(DeviceTelemetry),
    Command {
        req_id: u64,
        command: ControlCommand,
    },
    Result(ControlResult),
}

impl FleetMessage {
    pub const FEATURE: FeatureId = FeatureId::CONTROL;
    pub const KINDS: &'static [u16] = &[1, 2, 3];

    pub fn kind(&self) -> u16 {
        match self {
            Self::Telemetry(_) => 1,
            Self::Command { .. } => 2,
            Self::Result(_) => 3,
        }
    }

    pub fn to_envelope(&self) -> Result<Envelope, EncodeError> {
        let payload = match self {
            Self::Telemetry(t) => encode_payload(t)?,
            Self::Command { req_id, command } => encode_payload(&CommandWire {
                req_id: *req_id,
                command: command.clone(),
            })?,
            Self::Result(r) => encode_payload(r)?,
        };
        Ok(Envelope {
            feature: Self::FEATURE,
            kind: self.kind(),
            payload,
        })
    }

    pub fn decode(kind: u16, payload: &[u8]) -> Result<Self, DecodeError> {
        match kind {
            1 => decode_payload::<DeviceTelemetry>(payload).map(Self::Telemetry),
            2 => decode_payload::<CommandWire>(payload).map(|w| Self::Command {
                req_id: w.req_id,
                command: w.command,
            }),
            3 => decode_payload::<ControlResult>(payload).map(Self::Result),
            _ => Err(DecodeError::UnknownKind {
                feature: Self::FEATURE,
                kind,
            }),
        }
    }

    pub fn from_envelope(env: &EnvelopeRef<'_>) -> Result<Self, DecodeError> {
        if env.feature != Self::FEATURE {
            return Err(DecodeError::Invalid("envelope belongs to another feature"));
        }
        Self::decode(env.kind, env.payload)
    }
}

impl From<DeviceTelemetry> for FleetMessage {
    fn from(m: DeviceTelemetry) -> Self {
        Self::Telemetry(m)
    }
}

impl From<ControlResult> for FleetMessage {
    fn from(m: ControlResult) -> Self {
        Self::Result(m)
    }
}

/// Strictly validates a URL for `ControlCommand::OpenUrl`:
/// - Only lowercase `http://` or `https://` schemes
/// - Length in `1..=MAX_URL_LEN`
/// - No control chars (`Cc`), whitespace, Unicode Bidi / invisible format / tag / noncharacter
///   codepoints, or shell/URI-unsafe metacharacters (`\`, `"`, `'`, `` ` ``, `<`, `>`, `|`, `;`,
///   `$`, `^`, `{`, `}`)
/// - Single optional userinfo without `@` or unsafe chars
/// - Non-empty valid host (alphanumeric/IDN labels, IPv4, or strict RFC 4291 bracketed IPv6)
///   and optional canonical numeric port (`1..=65535`, no leading zeros)
pub fn validate_http_url(url: &str) -> Result<(), DecodeError> {
    if url.is_empty() || url.len() > MAX_URL_LEN {
        return Err(DecodeError::Invalid("url length out of range"));
    }
    for ch in url.chars() {
        if ch.is_control()
            || ch.is_whitespace()
            || is_forbidden_url_unicode(ch)
            || matches!(
                ch,
                '\\' | '"' | '\'' | '<' | '>' | '`' | '|' | ';' | '$' | '^' | '{' | '}'
            )
        {
            return Err(DecodeError::Invalid("url contains forbidden character"));
        }
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or(DecodeError::Invalid("url must use http:// or https://"))?;

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(DecodeError::Invalid("url host is empty"));
    }
    let host_port = match authority.rsplit_once('@') {
        Some((userinfo, hp)) => {
            if userinfo.is_empty() || userinfo.contains('@') {
                return Err(DecodeError::Invalid("invalid url userinfo"));
            }
            if !userinfo.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || matches!(c, '-' | '.' | '_' | '~' | '%' | ':' | '!' | '+' | '=')
            }) {
                return Err(DecodeError::Invalid("invalid character in url userinfo"));
            }
            hp
        }
        None => authority,
    };
    if host_port.is_empty() {
        return Err(DecodeError::Invalid("url host is empty"));
    }

    if let Some(after_open) = host_port.strip_prefix('[') {
        let Some((ipv6, tail)) = after_open.split_once(']') else {
            return Err(DecodeError::Invalid("unclosed ipv6 literal in url"));
        };
        if ipv6.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(DecodeError::Invalid("invalid ipv6 host in url"));
        }
        if !tail.is_empty() {
            let Some(port) = tail.strip_prefix(':') else {
                return Err(DecodeError::Invalid("unexpected suffix after ipv6 host"));
            };
            validate_port(port)?;
        }
        return Ok(());
    }

    let (host, port_opt) = match host_port.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (host_port, None),
    };
    if host.is_empty()
        || !host.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || c == '.'
                || c == '-'
                || (!c.is_ascii() && c.is_alphanumeric())
        })
        || host
            .split('.')
            .any(|label| label.is_empty() || label.starts_with('-') || label.ends_with('-'))
    {
        return Err(DecodeError::Invalid("invalid url host"));
    }
    if let Some(port) = port_opt {
        validate_port(port)?;
    }
    Ok(())
}

/// Rejects Unicode Bidi override/isolate controls, invisible zero-width/BOM format
/// characters, Unicode tag characters, and permanent noncharacters.
fn is_forbidden_url_unicode(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x00AD
            | 0x034F
            | 0x061C
            | 0x115F..=0x1160
            | 0x17B4..=0x17B5
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0xFDD0..=0xFDEF
            | 0xE0000..=0xE007F
    ) || (cp & 0xFFFF) >= 0xFFFE
}

fn validate_port(port: &str) -> Result<(), DecodeError> {
    if port.is_empty()
        || port.len() > 5
        || port.starts_with('0')
        || !port.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(DecodeError::Invalid("invalid url port"));
    }
    let parsed: u16 = port
        .parse()
        .map_err(|_| DecodeError::Invalid("url port out of range"))?;
    if parsed == 0 {
        return Err(DecodeError::Invalid("url port must be non-zero"));
    }
    Ok(())
}

impl Validate for ControlCapabilities {}

impl Validate for DeviceTelemetry {
    fn validate(&self) -> Result<(), DecodeError> {
        if self.battery_percent.is_some_and(|p| p > 100) {
            return Err(DecodeError::Invalid("battery percent out of range"));
        }
        if self.volume.is_some_and(|v| v > 100) {
            return Err(DecodeError::Invalid("volume out of range"));
        }
        for (i, mac) in self.lan_macs.iter().enumerate() {
            if *mac == [0; 6] || *mac == [0xff; 6] {
                return Err(DecodeError::Invalid("invalid lan mac address"));
            }
            if self.lan_macs[..i].contains(mac) {
                return Err(DecodeError::Invalid("duplicate lan mac address"));
            }
        }
        Ok(())
    }
}

impl Validate for ControlCommand {
    fn validate(&self) -> Result<(), DecodeError> {
        match self {
            Self::SetVolume(v) if *v > 100 => Err(DecodeError::Invalid("volume out of range")),
            Self::OpenUrl(url) => validate_http_url(url.as_str()),
            _ => Ok(()),
        }
    }
}

impl Validate for ControlResult {}

impl Validate for CommandWire {
    fn validate(&self) -> Result<(), DecodeError> {
        self.command.validate()
    }
}

impl Validate for FleetMessage {
    fn validate(&self) -> Result<(), DecodeError> {
        match self {
            Self::Telemetry(t) => t.validate(),
            Self::Command { command, .. } => command.validate(),
            Self::Result(r) => r.validate(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn roundtrip(m: FleetMessage) -> Result<FleetMessage, DecodeError> {
        let bytes = m.to_envelope().expect("encode").to_bytes();
        FleetMessage::from_envelope(&Envelope::parse(&bytes)?)
    }

    fn sample_telemetry() -> DeviceTelemetry {
        DeviceTelemetry {
            battery_percent: Some(85),
            battery_charging: true,
            volume: Some(42),
            muted: false,
            screen_locked: Some(false),
            active_network: Some(BoundedString::truncating("Office-5G")),
            app_version: BoundedString::truncating("0.2.0"),
            lan_macs: BoundedVec::try_from_vec(vec![[0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0x01]])
                .expect("fits"),
            capabilities: ControlCapabilities::all(),
        }
    }

    #[test]
    fn kinds_are_unique_and_errors_are_reported() {
        let set: HashSet<_> = FleetMessage::KINDS.iter().collect();
        assert_eq!(set.len(), FleetMessage::KINDS.len());
        assert_eq!(ControlCapabilities::none(), ControlCapabilities::default());
        assert_eq!(
            FleetMessage::decode(99, &[]),
            Err(DecodeError::UnknownKind {
                feature: FeatureId::CONTROL,
                kind: 99,
            })
        );
        let foreign = EnvelopeRef {
            feature: FeatureId::CORE,
            kind: 1,
            payload: &[],
        };
        assert!(FleetMessage::from_envelope(&foreign).is_err());
    }

    #[test]
    fn telemetry_validation_bounds_and_macs() {
        let ok = sample_telemetry();
        assert_eq!(
            roundtrip(ok.clone().into()).expect("valid"),
            ok.clone().into()
        );
        assert!(FleetMessage::from(ok.clone()).validate().is_ok());

        let mut bad_batt = ok.clone();
        bad_batt.battery_percent = Some(101);
        assert!(roundtrip(bad_batt.into()).is_err());

        let mut bad_vol = ok.clone();
        bad_vol.volume = Some(101);
        assert!(roundtrip(bad_vol.into()).is_err());

        let mut zero_mac = ok.clone();
        zero_mac.lan_macs = BoundedVec::try_from_vec(vec![[0; 6]]).expect("fits");
        assert!(roundtrip(zero_mac.into()).is_err());

        let mut bcast_mac = ok.clone();
        bcast_mac.lan_macs = BoundedVec::try_from_vec(vec![[0xff; 6]]).expect("fits");
        assert!(roundtrip(bcast_mac.into()).is_err());

        let mut dup_mac = ok;
        let m = [0x02, 0x11, 0x22, 0x33, 0x44, 0x55];
        dup_mac.lan_macs = BoundedVec::try_from_vec(vec![m, m]).expect("fits");
        assert!(roundtrip(dup_mac.into()).is_err());
    }

    #[test]
    fn commands_and_results_roundtrip_and_validate() {
        let valid_cmds = [
            ControlCommand::SetVolume(0),
            ControlCommand::SetVolume(100),
            ControlCommand::SetMute(true),
            ControlCommand::Media(MediaAction::PlayPause),
            ControlCommand::Media(MediaAction::Next),
            ControlCommand::Media(MediaAction::Prev),
            ControlCommand::Media(MediaAction::Stop),
            ControlCommand::LockScreen,
            ControlCommand::Sleep,
            ControlCommand::DisplayOff,
            ControlCommand::OpenUrl(BoundedString::truncating("https://example.com/a?b=1#c")),
            ControlCommand::PingDevice,
            ControlCommand::RequestState(StateRequest::Pause),
            ControlCommand::RequestState(StateRequest::Resume),
        ];
        for (idx, cmd) in valid_cmds.into_iter().enumerate() {
            let msg = FleetMessage::Command {
                req_id: idx as u64 + 1,
                command: cmd,
            };
            assert!(msg.validate().is_ok());
            assert_eq!(roundtrip(msg.clone()).expect("valid command"), msg);
        }

        let bad_vol = FleetMessage::Command {
            req_id: 99,
            command: ControlCommand::SetVolume(101),
        };
        assert!(bad_vol.validate().is_err());
        assert!(roundtrip(bad_vol).is_err());

        let res = ControlResult {
            req_id: 7,
            ok: true,
            message: BoundedString::truncating("done"),
        };
        assert!(FleetMessage::from(res.clone()).validate().is_ok());
        assert_eq!(
            roundtrip(res.clone().into()).expect("valid result"),
            res.into()
        );
    }

    #[test]
    fn open_url_strict_validation() {
        for good in [
            "http://example.com",
            "https://example.com/path/to/page?foo=bar&baz=1#top",
            "http://localhost:8080/health",
            "http://127.0.0.1:3000/",
            "http://[::1]:8080/test",
            "https://[2001:db8::1]/",
            "https://user@example.com/page",
            "https://example.com/@handle/post",
        ] {
            assert!(validate_http_url(good).is_ok(), "should accept {good}");
        }

        for bad in [
            "",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://example.com/file",
            "HTTPS://example.com",
            "http://",
            "https:///path",
            "https://:8080",
            "https://@example.com",
            "https://user@",
            "https://example.com:0",
            "https://example.com:99999",
            "https://example.com:abc",
            "https://.example.com",
            "https://-bad.example.com",
            "https://bad-.example.com",
            "https://a..b.example.com",
            "https://[unclosed",
            "https://[]/",
            "https://[::1]extra",
            "https://[zz::1]/",
            "https://example.com/has space",
            "https://example.com/line\nbreak",
            "https://example.com/cr\rbreak",
            "https://example.com/tab\tchar",
            "https://example.com/nul\x00byte",
            "https://example.com/del\x7fbyte",
            "https://example.com/back\\slash",
            "https://example.com/quote\"here",
            "https://example.com/<tag>",
            "https://example.com/`cmd`",
            // Dangerous URI schemes
            "data:text/html,<script>alert(1)</script>",
            "cmd:/c calc.exe",
            "ms-msdt:/id PCWDiagnostic",
            "--flag=evil",
            // Shell metacharacters
            "https://example.com/$(whoami)",
            "https://example.com/a;rm",
            "https://example.com/a|cat",
            "https://example.com/a'b",
            "https://example.com/a{b}",
            "https://example.com/a^b",
            // Unicode Bidi override / isolate / zero-width / C1 controls / fullwidth separators
            "https://example.com/\u{202E}exe.pdf",
            "https://example.com/\u{2066}spoof\u{2069}",
            "https://example.com/\u{200B}hidden",
            "https://example.com/\u{FEFF}bom",
            "https://example.com/\u{0085}nel",
            "https://example.com/\u{061C}alm",
            "https://example\u{FF0F}evil.com",
            "https://example\u{202E}.com",
            // Authority/IPv6/port edge cases
            "https://a@b@example.com/",
            "https://[:::::]/",
            "https://[1.2.3.4]/",
            "https://example.com:0080/",
        ] {
            assert!(validate_http_url(bad).is_err(), "should reject {bad:?}");
            let msg = FleetMessage::Command {
                req_id: 1,
                command: ControlCommand::OpenUrl(BoundedString::truncating(bad)),
            };
            assert!(roundtrip(msg).is_err(), "wire decode should reject {bad:?}");
        }

        let too_long = format!("https://example.com/{}", "a".repeat(MAX_URL_LEN));
        assert!(validate_http_url(&too_long).is_err());
    }
}
