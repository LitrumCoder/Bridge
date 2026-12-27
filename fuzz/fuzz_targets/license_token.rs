#![no_main]

use std::sync::OnceLock;

use bridge_license::{
    ED25519_PUBKEY_LEN, LICENSE_PREFIX, base64url, evaluate_state_with_public_key,
    key_pair_from_pkcs8, pubkey, public_key_from_pkcs8, signing_message,
    verify_signature_with_public_key, verify_with_public_key,
};
use libfuzzer_sys::fuzz_target;

// Deterministic RFC 8410 Ed25519 PKCS#8 v1 test key (never used in production; fuzzing only).
const FUZZ_TEST_PKCS8_DER: [u8; 48] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x10,
    0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f, 0x1e,
];

fn test_pubkey() -> &'static [u8; ED25519_PUBKEY_LEN] {
    static PK: OnceLock<[u8; ED25519_PUBKEY_LEN]> = OnceLock::new();
    PK.get_or_init(|| public_key_from_pkcs8(&FUZZ_TEST_PKCS8_DER).expect("valid fuzz PKCS#8"))
}

fn sign_raw_payload_b64(payload_b64: &str) -> String {
    static SIGNER: OnceLock<Box<dyn Fn(&[u8]) -> Vec<u8> + Send + Sync>> = OnceLock::new();
    let signer = SIGNER.get_or_init(|| {
        let kp = key_pair_from_pkcs8(&FUZZ_TEST_PKCS8_DER).expect("valid fuzz key pair");
        Box::new(move |msg: &[u8]| kp.sign(msg).as_ref().to_vec())
    });
    let msg = signing_message(payload_b64);
    let sig = signer(&msg);
    let sig_b64 = base64url::encode(&sig);
    format!("{LICENSE_PREFIX}{payload_b64}.{sig_b64}")
}

fuzz_target!(|data: &[u8]| {
    // 1. Base64url roundtrip and strict canonicality invariants.
    let encoded = base64url::encode(data);
    assert_eq!(
        base64url::decode(&encoded).expect("base64url encode->decode roundtrip"),
        data
    );
    if let Ok(as_str) = std::str::from_utf8(data) {
        if let Ok(decoded) = base64url::decode(as_str) {
            assert_eq!(
                base64url::encode(&decoded),
                as_str,
                "base64url::decode accepted non-canonical encoding"
            );
        }
    }

    // 2. Verify arbitrary raw strings/bytes against the embedded production key.
    let raw_token = String::from_utf8_lossy(data);
    let now_unix = if data.len() >= 8 {
        u64::from_le_bytes(data[0..8].try_into().expect("8 bytes"))
    } else {
        1_760_000_000
    };
    let trial_started_at = if data.len() >= 16 {
        u64::from_le_bytes(data[8..16].try_into().expect("8 bytes"))
    } else {
        1_759_900_000
    };

    let _ = verify_signature_with_public_key(&raw_token, pubkey::public_key());
    let _ = verify_with_public_key(&raw_token, pubkey::public_key(), now_unix);
    let _ = evaluate_state_with_public_key(
        trial_started_at,
        Some(&raw_token),
        pubkey::public_key(),
        now_unix,
    );

    // 3. Fuzz with a fuzzed 32-byte public key + arbitrary token remainder.
    if data.len() >= 48 {
        let mut fuzzed_pk = [0u8; ED25519_PUBKEY_LEN];
        fuzzed_pk.copy_from_slice(&data[16..48]);
        let remainder = String::from_utf8_lossy(&data[48..]);
        let _ = verify_with_public_key(&remainder, &fuzzed_pk, now_unix);
        let _ = evaluate_state_with_public_key(
            trial_started_at,
            Some(&remainder),
            &fuzzed_pk,
            now_unix,
        );
    }

    // 4. Sign arbitrary payload bytes with the fuzz test key so JSON parsing,
    // schema validation, expiration, and clock-rollback paths are deeply exercised.
    if data.len() >= 16 && data.len() <= 3072 {
        let payload_b64 = base64url::encode(&data[16..]);
        let signed = sign_raw_payload_b64(&payload_b64);
        if let Ok(payload) = verify_with_public_key(&signed, test_pubkey(), now_unix) {
            assert!(payload.validate().is_ok());
            assert!(!payload.is_expired(now_unix));
        }
        let _ = evaluate_state_with_public_key(
            trial_started_at,
            Some(&signed),
            test_pubkey(),
            now_unix,
        );
    }
});
