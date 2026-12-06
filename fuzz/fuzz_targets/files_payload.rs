#![no_main]

use bridge_protocol::files::{BulkHeader, FilesMessage};
use bridge_protocol::{decode_payload, encode_payload};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(hdr) = decode_payload::<BulkHeader>(data) {
        let raw = encode_payload(&hdr).expect("decoded header must re-encode");
        assert_eq!(
            decode_payload::<BulkHeader>(&raw).expect("header roundtrip"),
            hdr
        );
    }
    if data.len() < 2 {
        return;
    }
    let kind = u16::from_le_bytes([data[0], data[1]]) % 16;
    if let Ok(msg) = FilesMessage::decode(kind, &data[2..]) {
        let env = msg.to_envelope().expect("decoded message must re-encode");
        assert_eq!(
            FilesMessage::decode(env.kind, &env.payload).expect("roundtrip"),
            msg
        );
    }
});
