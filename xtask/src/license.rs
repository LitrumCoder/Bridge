use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use bridge_license::{
    LicensePayload, LicensePlan, SCHEMA_VERSION, SECS_PER_DAY, base64url, key_pair_from_pkcs8,
    public_key_from_pkcs8, sign_payload_with_key_pair, verify, verify_with_public_key,
};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::Ed25519KeyPair;

/// Default private signing key location (strictly outside the git repository).
pub(crate) const DEFAULT_KEY_PATH: &str =
    r"D:\gemini\assets\bridge-release\license-signing-key.pem";

const PEM_HEADER: &str = "-----BEGIN PRIVATE KEY-----";
const PEM_FOOTER: &str = "-----END PRIVATE KEY-----";
const STD_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn run_keygen(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut out_path = PathBuf::from(DEFAULT_KEY_PATH);
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                let Some(val) = args.get(i) else {
                    return Err("--out requires a file path".into());
                };
                out_path = PathBuf::from(val);
            }
            "--force" => force = true,
            other => return Err(format!("unknown license-keygen flag `{other}`")),
        }
        i += 1;
    }

    ensure_outside_repo(&out_path, repo_root)?;

    if out_path.exists() && !force {
        return Err(format!(
            "signing key already exists at {} (pass --force to overwrite)",
            out_path.display()
        ));
    }

    let pubkey_rs = repo_root
        .join("crates")
        .join("license")
        .join("src")
        .join("pubkey.rs");
    let pubkey = generate_keypair_and_update_pubkey(&out_path, &pubkey_rs)?;

    println!("private key written to: {}", out_path.display());
    println!("public key updated in:  {}", pubkey_rs.display());
    println!("public key (hex):       {}", hex_encode(&pubkey));
    println!("public key (base64url): {}", base64url::encode(&pubkey));
    Ok(())
}

pub(crate) fn run_sign(args: &[String]) -> Result<(), String> {
    let mut plan: Option<LicensePlan> = None;
    let mut holder: Option<String> = None;
    let mut days: Option<u64> = None;
    let mut lifetime = false;
    let mut max_devices: Option<u32> = None;
    let mut license_id: Option<String> = None;
    let mut key_file = PathBuf::from(DEFAULT_KEY_PATH);

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--plan" => {
                i += 1;
                let val = args.get(i).ok_or("--plan requires `pro` or `team`")?;
                plan = Some(LicensePlan::from_str(val)?);
            }
            "--holder" => {
                i += 1;
                let val = args.get(i).ok_or("--holder requires a value")?;
                holder = Some(val.clone());
            }
            "--days" => {
                i += 1;
                let val = args.get(i).ok_or("--days requires an integer")?;
                let parsed: u64 = val
                    .parse()
                    .map_err(|_| format!("invalid --days value `{val}`"))?;
                if parsed == 0 {
                    return Err("--days must be greater than 0".into());
                }
                days = Some(parsed);
            }
            "--lifetime" => lifetime = true,
            "--max-devices" => {
                i += 1;
                let val = args.get(i).ok_or("--max-devices requires an integer")?;
                let parsed: u32 = val
                    .parse()
                    .map_err(|_| format!("invalid --max-devices value `{val}`"))?;
                max_devices = Some(parsed);
            }
            "--license-id" => {
                i += 1;
                let val = args.get(i).ok_or("--license-id requires a value")?;
                license_id = Some(val.clone());
            }
            "--key-file" => {
                i += 1;
                let val = args.get(i).ok_or("--key-file requires a path")?;
                key_file = PathBuf::from(val);
            }
            other => return Err(format!("unknown sign-license flag `{other}`")),
        }
        i += 1;
    }

    if lifetime && days.is_some() {
        return Err("--lifetime and --days cannot be used together".into());
    }
    let plan = plan.ok_or("missing required --plan <pro|team>")?;
    let holder = holder.ok_or("missing required --holder <name>")?;

    let now = unix_now()?;
    let expires_at = if lifetime {
        None
    } else if let Some(d) = days {
        let delta = d
            .checked_mul(SECS_PER_DAY)
            .ok_or("duration overflows unix timestamp")?;
        let exp = now
            .checked_add(delta)
            .ok_or("expiration timestamp overflow")?;
        Some(exp)
    } else {
        // Default to lifetime when neither --days nor --lifetime is specified.
        None
    };

    let license_id = match license_id {
        Some(id) => id,
        None => random_license_id()?,
    };
    let max_devices = max_devices.unwrap_or_else(|| plan.default_max_devices());

    let payload = LicensePayload {
        v: SCHEMA_VERSION,
        plan,
        holder,
        license_id,
        issued_at: now,
        expires_at,
        max_devices,
    };

    let token = sign_license_from_pem(&key_file, &payload, now)?;
    println!("{token}");
    Ok(())
}

pub(crate) fn run_verify(args: &[String]) -> Result<(), String> {
    let mut token: Option<String> = None;
    let mut pubkey_hex: Option<String> = None;
    let mut now_override: Option<u64> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--pubkey-hex" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or("--pubkey-hex requires a 64-char hex key")?;
                pubkey_hex = Some(val.clone());
            }
            "--now" => {
                i += 1;
                let val = args.get(i).ok_or("--now requires a unix timestamp")?;
                let parsed: u64 = val
                    .parse()
                    .map_err(|_| format!("invalid --now value `{val}`"))?;
                now_override = Some(parsed);
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown verify-license flag `{other}`"));
            }
            other => {
                if token.is_some() {
                    return Err(format!("unexpected extra argument `{other}`"));
                }
                token = Some(other.to_owned());
            }
        }
        i += 1;
    }

    let token = token.ok_or("missing license token argument")?;
    let now = match now_override {
        Some(ts) => ts,
        None => unix_now()?,
    };
    let payload = match pubkey_hex {
        Some(hex) => {
            let key = hex_decode_32(&hex)?;
            verify_with_public_key(&token, &key, now).map_err(|e| e.to_string())?
        }
        None => verify(&token, now).map_err(|e| e.to_string())?,
    };
    let json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    println!("{json}");
    Ok(())
}

fn hex_decode_32(hex: &str) -> Result<[u8; 32], String> {
    let trimmed = hex.trim();
    if trimmed.len() != 64 {
        return Err(format!(
            "expected 64-character hex public key, got {} chars",
            trimmed.len()
        ));
    }
    let mut out = [0u8; 32];
    let (chunks, _) = trimmed.as_bytes().as_chunks::<2>();
    for (idx, chunk) in chunks.iter().enumerate() {
        let s = std::str::from_utf8(chunk).map_err(|_| "invalid UTF-8 in hex key")?;
        out[idx] = u8::from_str_radix(s, 16)
            .map_err(|_| format!("invalid hex byte `{s}` in public key"))?;
    }
    Ok(out)
}

fn generate_keypair_and_update_pubkey(
    out_path: &Path,
    pubkey_rs_path: &Path,
) -> Result<[u8; 32], String> {
    let rng = SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| "failed to generate Ed25519 key pair".to_owned())?;
    let pkcs8_der = doc.as_ref();
    let pubkey = public_key_from_pkcs8(pkcs8_der).map_err(|e| e.to_string())?;

    let pem = encode_pkcs8_pem(pkcs8_der);
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    write_private_file(out_path, pem.as_bytes())?;

    let rendered = render_pubkey_rs(&pubkey);
    std::fs::write(pubkey_rs_path, rendered)
        .map_err(|e| format!("cannot write {}: {e}", pubkey_rs_path.display()))?;

    Ok(pubkey)
}

fn sign_license_from_pem(
    key_file: &Path,
    payload: &LicensePayload,
    now: u64,
) -> Result<String, String> {
    let pem = std::fs::read_to_string(key_file)
        .map_err(|e| format!("cannot read signing key {}: {e}", key_file.display()))?;
    let der = decode_pkcs8_pem(&pem)?;
    let kp = key_pair_from_pkcs8(&der).map_err(|e| e.to_string())?;
    let pubkey = public_key_from_pkcs8(&der).map_err(|e| e.to_string())?;

    let token = sign_payload_with_key_pair(payload, &kp).map_err(|e| e.to_string())?;

    // Always self-verify against the signing key's public key, and also against the
    // embedded production key when they match.
    let verified = verify_with_public_key(&token, &pubkey, now)
        .map_err(|e| format!("self-verification failed: {e}"))?;
    if verified != *payload {
        return Err("self-verification payload mismatch".into());
    }
    if &pubkey == bridge_license::pubkey::public_key() {
        verify(&token, now)
            .map_err(|e| format!("self-verification against embedded pubkey failed: {e}"))?;
    }
    Ok(token)
}

fn ensure_outside_repo(out_path: &Path, repo_root: &Path) -> Result<(), String> {
    let abs_out = resolve_normalized(out_path)?;
    let abs_repo = resolve_normalized(repo_root)?;
    if is_path_within(&abs_out, &abs_repo) {
        return Err(format!(
            "refusing to save private key inside the repository ({}); choose a path outside {}",
            abs_out.display(),
            abs_repo.display()
        ));
    }
    Ok(())
}

fn resolve_normalized(path: &Path) -> Result<PathBuf, String> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("cannot determine current directory: {e}"))?
            .join(path)
    };

    // Canonicalize the deepest existing ancestor so symlinks / drive letters / short names match.
    let mut existing = joined.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent;
    }

    let mut base = if existing.exists() {
        std::fs::canonicalize(existing).unwrap_or_else(|_| existing.to_path_buf())
    } else {
        joined
    };
    for part in tail.into_iter().rev() {
        base.push(part);
    }

    Ok(lexical_clean(&base))
}

fn lexical_clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn is_path_within(candidate: &Path, root: &Path) -> bool {
    if cfg!(windows) {
        let norm = |p: &Path| {
            let s = p.to_string_lossy().to_ascii_lowercase();
            let s = s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned();
            s.trim_end_matches(['\\', '/']).to_owned()
        };
        let c = norm(candidate);
        let r = norm(root);
        c == r || c.starts_with(&format!(r"{r}\")) || c.starts_with(&format!("{r}/"))
    } else {
        candidate.starts_with(root)
    }
}

fn write_private_file(path: &Path, data: &[u8]) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
        f.write_all(data)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, data).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }
}

fn render_pubkey_rs(pubkey: &[u8; 32]) -> String {
    let format_row = |slice: &[u8]| -> String {
        slice
            .iter()
            .map(|b| format!("0x{b:02x},"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let row0 = format_row(&pubkey[..16]);
    let row1 = format_row(&pubkey[16..]);
    format!(
        "//! Embedded Ed25519 public key used for offline Bridge license verification.\n\
         //!\n\
         //! Updated automatically by `cargo xtask license-keygen`.\n\
         \n\
         /// 32-byte raw Ed25519 verifying key for production Bridge Pro / Team licenses.\n\
         pub const PUBLIC_KEY: [u8; 32] = [\n\
         \x20   {row0}\n\
         \x20   {row1}\n\
         ];\n\
         \n\
         /// Returns the embedded production Ed25519 public key.\n\
         pub const fn public_key() -> &'static [u8; 32] {{\n\
         \x20   &PUBLIC_KEY\n\
         }}\n"
    )
}

fn random_license_id() -> Result<String, String> {
    let rng = SystemRandom::new();
    let mut buf = [0u8; 8];
    rng.fill(&mut buf)
        .map_err(|_| "OS randomness failed while generating license_id".to_owned())?;
    Ok(format!("lic_{}", hex_encode(&buf)))
}

fn unix_now() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| "system clock is before UNIX_EPOCH".to_owned())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn encode_pkcs8_pem(der: &[u8]) -> String {
    let b64 = base64_std_encode(der);
    let mut out = String::with_capacity(b64.len() + 64);
    out.push_str(PEM_HEADER);
    out.push('\n');
    for chunk in b64.as_bytes().chunks(64) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str(PEM_FOOTER);
    out.push('\n');
    out
}

fn decode_pkcs8_pem(pem: &str) -> Result<Vec<u8>, String> {
    let start = pem
        .find(PEM_HEADER)
        .ok_or("PEM file is missing `-----BEGIN PRIVATE KEY-----` header")?;
    let after_header = &pem[start + PEM_HEADER.len()..];
    let end = after_header
        .find(PEM_FOOTER)
        .ok_or("PEM file is missing `-----END PRIVATE KEY-----` footer")?;
    let body: String = after_header[..end]
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    base64_std_decode(&body).ok_or_else(|| "invalid base64 inside PEM private key".to_owned())
}

fn base64_std_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let (chunks, remainder) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(STD_ALPHABET[((n >> 18) & 0x3F) as usize] as char);
        out.push(STD_ALPHABET[((n >> 12) & 0x3F) as usize] as char);
        out.push(STD_ALPHABET[((n >> 6) & 0x3F) as usize] as char);
        out.push(STD_ALPHABET[(n & 0x3F) as usize] as char);
    }
    match remainder {
        [a] => {
            let n = u32::from(*a);
            out.push(STD_ALPHABET[(n >> 2) as usize] as char);
            out.push(STD_ALPHABET[((n & 0x03) << 4) as usize] as char);
            out.push_str("==");
        }
        [a, b] => {
            let n = (u32::from(*a) << 8) | u32::from(*b);
            out.push(STD_ALPHABET[(n >> 10) as usize] as char);
            out.push(STD_ALPHABET[((n >> 4) & 0x3F) as usize] as char);
            out.push(STD_ALPHABET[((n & 0x0F) << 2) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

fn base64_std_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let (chunks, _) = bytes.as_chunks::<4>();
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx + 1 == bytes.len() / 4;
        let v0 = val(chunk[0])?;
        let v1 = val(chunk[1])?;
        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' || (v1 & 0x0F) != 0 {
                return None;
            }
            out.push((v0 << 2) | (v1 >> 4));
        } else if chunk[3] == b'=' {
            if !is_last {
                return None;
            }
            let v2 = val(chunk[2])?;
            if (v2 & 0x03) != 0 {
                return None;
            }
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
        } else {
            let v2 = val(chunk[2])?;
            let v3 = val(chunk[3])?;
            out.push((v0 << 2) | (v1 >> 4));
            out.push((v1 << 4) | (v2 >> 2));
            out.push((v2 << 6) | v3);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_key_inside_repository_root() {
        let repo = std::env::temp_dir().join(format!("bridge-xtask-repo-{}", std::process::id()));
        std::fs::create_dir_all(&repo).unwrap();
        let inside = repo.join("secret.pem");
        assert!(ensure_outside_repo(&inside, &repo).is_err());

        let nested = repo.join("crates").join("license").join("key.pem");
        assert!(ensure_outside_repo(&nested, &repo).is_err());

        let outside =
            std::env::temp_dir().join(format!("bridge-xtask-outside-{}.pem", std::process::id()));
        assert!(ensure_outside_repo(&outside, &repo).is_ok());

        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn keygen_pem_roundtrip_and_sign_verify() {
        let dir = std::env::temp_dir().join(format!("bridge-xtask-keygen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pem_path = dir.join("test-signing-key.pem");
        let pubkey_rs = dir.join("pubkey.rs");

        let pubkey = generate_keypair_and_update_pubkey(&pem_path, &pubkey_rs).unwrap();
        let pem_text = std::fs::read_to_string(&pem_path).unwrap();
        assert!(pem_text.starts_with(PEM_HEADER));
        assert!(pem_text.trim_end().ends_with(PEM_FOOTER));

        let rs_text = std::fs::read_to_string(&pubkey_rs).unwrap();
        assert!(rs_text.contains("pub const PUBLIC_KEY: [u8; 32] = ["));

        let now = 1_750_000_000u64;
        let payload = LicensePayload {
            v: SCHEMA_VERSION,
            plan: LicensePlan::Pro,
            holder: "Test Buyer".into(),
            license_id: "lic_test_xtask".into(),
            issued_at: now,
            expires_at: Some(now + 30 * SECS_PER_DAY),
            max_devices: 0,
        };
        let token = sign_license_from_pem(&pem_path, &payload, now).unwrap();
        let verified = verify_with_public_key(&token, &pubkey, now + 100).unwrap();
        assert_eq!(verified, payload);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
