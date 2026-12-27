//! Strict RFC 4648 §5 base64url encoder/decoder without padding.
//!
//! Decoding rejects padding (`=`), non-URL alphabet characters (`+`, `/`), whitespace,
//! invalid lengths (`len % 4 == 1`), and non-canonical trailing bits.

use std::fmt;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Error returned when a string is not canonical unpadded RFC 4648 base64url.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Base64UrlError;

impl fmt::Display for Base64UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid canonical base64url encoding")
    }
}

impl std::error::Error for Base64UrlError {}

/// Encodes `input` as canonical base64url without `=` padding.
pub fn encode(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let out_len = (input.len() / 3) * 4
        + match input.len() % 3 {
            0 => 0,
            1 => 2,
            _ => 3,
        };
    let mut out = String::with_capacity(out_len);
    let (chunks, remainder) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 0x3F) as usize] as char);
        out.push(ALPHABET[((n >> 6) & 0x3F) as usize] as char);
        out.push(ALPHABET[(n & 0x3F) as usize] as char);
    }
    match remainder {
        [a] => {
            let n = u32::from(*a);
            out.push(ALPHABET[(n >> 2) as usize] as char);
            out.push(ALPHABET[((n & 0x03) << 4) as usize] as char);
        }
        [a, b] => {
            let n = (u32::from(*a) << 8) | u32::from(*b);
            out.push(ALPHABET[(n >> 10) as usize] as char);
            out.push(ALPHABET[((n >> 4) & 0x3F) as usize] as char);
            out.push(ALPHABET[((n & 0x0F) << 2) as usize] as char);
        }
        _ => {}
    }
    out
}

/// Decodes a strict, canonical, unpadded RFC 4648 base64url string.
pub fn decode(input: &str) -> Result<Vec<u8>, Base64UrlError> {
    let bytes = input.as_bytes();
    let rem = bytes.len() % 4;
    if rem == 1 {
        return Err(Base64UrlError);
    }
    let out_len = (bytes.len() / 4) * 3
        + match rem {
            0 => 0,
            2 => 1,
            _ => 2,
        };
    let mut out = Vec::with_capacity(out_len);
    let (chunks, remainder) = bytes.as_chunks::<4>();
    for chunk in chunks {
        let v0 = decode_sextet(chunk[0])?;
        let v1 = decode_sextet(chunk[1])?;
        let v2 = decode_sextet(chunk[2])?;
        let v3 = decode_sextet(chunk[3])?;
        let n =
            (u32::from(v0) << 18) | (u32::from(v1) << 12) | (u32::from(v2) << 6) | u32::from(v3);
        out.push(((n >> 16) & 0xFF) as u8);
        out.push(((n >> 8) & 0xFF) as u8);
        out.push((n & 0xFF) as u8);
    }
    match remainder {
        [] => {}
        [c0, c1] => {
            let v0 = decode_sextet(*c0)?;
            let v1 = decode_sextet(*c1)?;
            // Reject non-canonical trailing 4 bits.
            if (v1 & 0x0F) != 0 {
                return Err(Base64UrlError);
            }
            out.push((v0 << 2) | (v1 >> 4));
        }
        [c0, c1, c2] => {
            let v0 = decode_sextet(*c0)?;
            let v1 = decode_sextet(*c1)?;
            let v2 = decode_sextet(*c2)?;
            // Reject non-canonical trailing 2 bits.
            if (v2 & 0x03) != 0 {
                return Err(Base64UrlError);
            }
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
        }
        _ => return Err(Base64UrlError),
    }
    Ok(out)
}

#[inline]
fn decode_sextet(b: u8) -> Result<u8, Base64UrlError> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'-' => Ok(62),
        b'_' => Ok(63),
        _ => Err(Base64UrlError),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4648_vectors_and_url_alphabet() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"f"), "Zg");
        assert_eq!(encode(b"fo"), "Zm8");
        assert_eq!(encode(b"foo"), "Zm9v");
        assert_eq!(encode(b"foob"), "Zm9vYg");
        assert_eq!(encode(b"fooba"), "Zm9vYmE");
        assert_eq!(encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode(&[0xFB, 0xFF, 0xBF]), "-_-_");

        for sample in [
            b"".as_slice(),
            b"f",
            b"fo",
            b"foo",
            b"foob",
            b"fooba",
            b"foobar",
            &[0x00, 0xFF, 0xFB, 0xFE, 0xEF, 0x80, 0x7F],
        ] {
            let enc = encode(sample);
            assert_eq!(decode(&enc).unwrap(), sample);
        }
    }

    #[test]
    fn rejects_padding_non_url_chars_and_non_canonical_tails() {
        // Padding rejected
        assert!(decode("Zg==").is_err());
        assert!(decode("Zm8=").is_err());
        // Invalid length (mod 4 == 1)
        assert!(decode("A").is_err());
        assert!(decode("AAAAA").is_err());
        // Standard base64 chars rejected
        assert!(decode("+/+/").is_err());
        // Whitespace rejected
        assert!(decode("Zm9v\n").is_err());
        assert!(decode("Zm 9v").is_err());
        // Non-canonical trailing bits: "Zg" encodes b"f" (0x66 -> 011001 100000);
        // "Zh" has low bit set (011001 100001) -> must be rejected.
        assert!(decode("Zh").is_err());
        // "Zm8" encodes b"fo"; "Zm9" has trailing bit set -> must be rejected.
        assert!(decode("Zm9").is_err());
    }
}
