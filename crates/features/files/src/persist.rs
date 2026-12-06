//! Persistence for interrupted outgoing transfers across `bridged` restarts.

use std::path::{Path, PathBuf};

use bridge_core::PeerId;
use bridge_protocol::files::TransferId;
use tracing::warn;

const FILE_NAME: &str = "outgoing.tsv";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PersistedOut {
    pub id: TransferId,
    pub peer: PeerId,
    pub root_paths: Vec<PathBuf>,
}

pub(crate) fn load(dir: &Path) -> Vec<PersistedOut> {
    let path = dir.join(FILE_NAME);
    let text = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            warn!(path = %path.display(), "cannot read outgoing transfers state: {e}");
            return Vec::new();
        }
    };
    let mut entries = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        match decode_line(trimmed) {
            Some(entry) => entries.push(entry),
            None => warn!("skipping malformed outgoing transfer state line"),
        }
    }
    entries
}

pub(crate) fn save(dir: &Path, entries: &[PersistedOut]) -> std::io::Result<()> {
    let path = dir.join(FILE_NAME);
    if entries.is_empty() {
        match std::fs::remove_file(&path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        }
    }
    std::fs::create_dir_all(dir)?;
    let mut out = String::from("# transfer_id\tpeer_id\tpaths...\n");
    for e in entries {
        out.push_str(&encode_hex(&e.id.0));
        out.push('\t');
        out.push_str(&e.peer.to_base32());
        for p in &e.root_paths {
            out.push('\t');
            out.push_str(&encode_path(p));
        }
        out.push('\n');
    }
    let tmp = path.with_extension("tsv.tmp");
    std::fs::write(&tmp, out.as_bytes())?;
    std::fs::rename(&tmp, &path)
}

fn decode_line(line: &str) -> Option<PersistedOut> {
    let mut parts = line.split('\t');
    let id_hex = parts.next()?;
    let peer_b32 = parts.next()?;
    let id = TransferId(decode_hex_16(id_hex)?);
    let peer = PeerId::from_base32(peer_b32)?;
    let mut root_paths = Vec::new();
    for field in parts {
        root_paths.push(decode_path(field)?);
    }
    if root_paths.is_empty() {
        return None;
    }
    Some(PersistedOut {
        id,
        peer,
        root_paths,
    })
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let (chunks, _) = s.as_bytes().as_chunks::<2>();
    for pair in chunks {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn decode_hex_16(s: &str) -> Option<[u8; 16]> {
    let bytes = decode_hex(s)?;
    bytes.try_into().ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn encode_path(path: &Path) -> String {
    if let Some(s) = path.to_str() {
        let mut out = String::from("u:");
        for b in s.as_bytes() {
            match b {
                b'%' | b'\t' | b'\r' | b'\n' => {
                    out.push('%');
                    out.push_str(&encode_hex(&[*b]));
                }
                _ => out.push(*b as char),
            }
        }
        return out;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        format!("x:{}", encode_hex(path.as_os_str().as_bytes()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let bytes: Vec<u8> = path
            .as_os_str()
            .encode_wide()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        format!("w:{}", encode_hex(&bytes))
    }
    #[cfg(not(any(unix, windows)))]
    {
        String::new()
    }
}

fn decode_path(s: &str) -> Option<PathBuf> {
    if let Some(rest) = s.strip_prefix("u:") {
        let bytes = percent_decode(rest.as_bytes())?;
        let text = String::from_utf8(bytes).ok()?;
        return Some(PathBuf::from(text));
    }
    #[cfg(unix)]
    if let Some(rest) = s.strip_prefix("x:") {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let bytes = decode_hex(rest)?;
        return Some(PathBuf::from(OsString::from_vec(bytes)));
    }
    #[cfg(windows)]
    if let Some(rest) = s.strip_prefix("w:") {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let bytes = decode_hex(rest)?;
        if !bytes.len().is_multiple_of(2) {
            return None;
        }
        let (chunks, _) = bytes.as_chunks::<2>();
        let wide: Vec<u16> = chunks.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return Some(PathBuf::from(OsString::from_wide(&wide)));
    }
    None
}

fn percent_decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%' {
            let hi = hex_nibble(*input.get(i + 1)?)?;
            let lo = hex_nibble(*input.get(i + 2)?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persist_roundtrip_handles_spaces_tabs_and_multiple_paths() {
        let dir = std::env::temp_dir().join(format!("bridge-files-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let entry = PersistedOut {
            id: TransferId([0x42; 16]),
            peer: bridge_protocol::DeviceId([0x19; 32]),
            root_paths: vec![
                PathBuf::from("folder with spaces/a\tb%c.txt"),
                PathBuf::from("second/item.bin"),
            ],
        };
        save(&dir, std::slice::from_ref(&entry)).unwrap();
        let loaded = load(&dir);
        assert_eq!(loaded, vec![entry]);

        save(&dir, &[]).unwrap();
        assert!(load(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_lines_are_skipped() {
        let dir =
            std::env::temp_dir().join(format!("bridge-files-persist-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let good = PersistedOut {
            id: TransferId([7; 16]),
            peer: bridge_protocol::DeviceId([9; 32]),
            root_paths: vec![PathBuf::from("ok.txt")],
        };
        std::fs::write(
            dir.join(FILE_NAME),
            format!(
                "# comment\nbadline\n{}\t{}\tu:ok.txt\n00\tbadpeer\n",
                encode_hex(&good.id.0),
                good.peer.to_base32()
            ),
        )
        .unwrap();
        assert_eq!(load(&dir), vec![good]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
