#![no_main]

use bridge_protocol::input::{InputMessage, Motion};
use bridge_protocol::{decode_payload, encode_payload};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(motion) = decode_payload::<Motion>(data) {
        let raw = encode_payload(&motion).expect("decoded motion must re-encode");
        assert_eq!(
            decode_payload::<Motion>(&raw).expect("motion roundtrip"),
            motion
        );
    }
    if data.len() < 2 {
        return;
    }
    let kind = u16::from_le_bytes([data[0], data[1]]) % 16;
    if let Ok(msg) = InputMessage::decode(kind, &data[2..]) {
        let env = msg.to_envelope().expect("decoded message must re-encode");
        assert_eq!(
            InputMessage::decode(env.kind, &env.payload).expect("roundtrip"),
            msg
        );
    }
});
