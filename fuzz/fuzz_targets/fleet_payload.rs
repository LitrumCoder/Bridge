#![no_main]

use bridge_protocol::fleet::{
    ControlCommand, DeviceTelemetry, FleetMessage, MAX_URL_LEN, validate_http_url,
};
use bridge_protocol::{EnvelopeRef, decode_payload};
use libfuzzer_sys::fuzz_target;

fn assert_url_security_invariants(url: &str) {
    assert!(!url.is_empty() && url.len() <= MAX_URL_LEN);
    assert!(url.starts_with("http://") || url.starts_with("https://"));
    assert!(!url.starts_with('-'));
    for ch in url.chars() {
        assert!(!ch.is_control(), "accepted URL contained control char");
        assert!(!ch.is_whitespace(), "accepted URL contained whitespace");
        assert!(
            !matches!(
                ch,
                '\\' | '"' | '\'' | '<' | '>' | '`' | '|' | ';' | '$' | '^' | '{' | '}'
            ),
            "accepted URL contained shell/URI metacharacter"
        );
    }
}

fuzz_target!(|data: &[u8]| {
    if data.len() >= 2 {
        let kind = u16::from_le_bytes([data[0], data[1]]) % 16;
        if let Ok(msg) = FleetMessage::decode(kind, &data[2..]) {
            let env = msg
                .to_envelope()
                .expect("decoded FleetMessage must re-encode");
            let env_ref = EnvelopeRef {
                feature: env.feature,
                kind: env.kind,
                payload: &env.payload,
            };
            assert_eq!(
                FleetMessage::from_envelope(&env_ref).expect("FleetMessage roundtrip"),
                msg
            );
            if let FleetMessage::Command {
                command: ControlCommand::OpenUrl(ref url),
                ..
            } = msg
            {
                assert!(validate_http_url(url.as_str()).is_ok());
                assert_url_security_invariants(url.as_str());
            }
        }
    }

    // Exercise standalone ControlCommand and DeviceTelemetry decoders on raw bytes.
    if let Ok(cmd) = decode_payload::<ControlCommand>(data) {
        if let ControlCommand::OpenUrl(ref url) = cmd {
            assert!(validate_http_url(url.as_str()).is_ok());
            assert_url_security_invariants(url.as_str());
        }
    }
    let _ = decode_payload::<DeviceTelemetry>(data);

    // Directly fuzz validate_http_url on arbitrary UTF-8 strings and scheme-prefixed variants.
    if let Ok(raw) = std::str::from_utf8(data) {
        if validate_http_url(raw).is_ok() {
            assert_url_security_invariants(raw);
        }
        if raw.len() <= MAX_URL_LEN {
            let https_candidate = format!("https://{raw}");
            if validate_http_url(&https_candidate).is_ok() {
                assert_url_security_invariants(&https_candidate);
            }
            let http_candidate = format!("http://{raw}");
            if validate_http_url(&http_candidate).is_ok() {
                assert_url_security_invariants(&http_candidate);
            }
        }
    }
});
