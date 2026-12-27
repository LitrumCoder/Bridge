//! CLI self-update checker & downloader (`bridge update --check` / `--download`)
//! with HTTPS allowlist, HTTP `Range` resume, optional Ed25519 manifest signature
//! verification (`ring`), and mandatory SHA-256 verification.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::{StatusCode, Url, header};
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/LitrumCoder/Bridge/releases/latest/download/update.json";
const DEFAULT_BETA_RELEASES_URL: &str =
    "https://api.github.com/repos/LitrumCoder/Bridge/releases?per_page=10";
const ALLOWED_HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_REDIRECTS: usize = 8;
const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
const MAX_SIGNATURE_BYTES: usize = 1024;
const MAX_ASSET_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Channel {
    Stable,
    Beta,
}

impl Channel {
    pub(crate) fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "stable" => Ok(Self::Stable),
            "beta" => Ok(Self::Beta),
            other => Err(format!(
                "unknown update channel `{other}` (expected stable or beta)"
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct UpdateManifest {
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) tag: String,
    #[serde(default)]
    pub(crate) html_url: String,
    #[serde(default)]
    pub(crate) notes: String,
    #[serde(default)]
    pub(crate) assets: Vec<ManifestAsset>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ManifestAsset {
    pub(crate) name: String,
    pub(crate) url: String,
    #[serde(default)]
    pub(crate) size: Option<u64>,
    pub(crate) sha256: String,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseEntry {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Clone, Debug)]
pub(crate) struct UpdateOptions {
    pub(crate) download: bool,
    pub(crate) install: bool,
    pub(crate) channel: Channel,
    pub(crate) out_dir: Option<PathBuf>,
    pub(crate) manifest_url: Option<String>,
    pub(crate) as_json: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UpdateOutcome {
    pub(crate) current_version: String,
    pub(crate) remote_version: String,
    pub(crate) update_available: bool,
    pub(crate) channel: String,
    pub(crate) asset_name: Option<String>,
    pub(crate) downloaded_path: Option<PathBuf>,
    pub(crate) sha256: Option<String>,
    pub(crate) html_url: String,
    pub(crate) notes: String,
}

pub(crate) async fn run_cli_update(opts: UpdateOptions) -> Result<(), String> {
    let current = env!("CARGO_PKG_VERSION").to_owned();
    let pubkey = option_env!("BRIDGE_UPDATE_PUBKEY")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            std::env::var("BRIDGE_UPDATE_PUBKEY")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .and_then(|raw| decode_ed25519_pubkey(&raw));
    let manifest_override = opts
        .manifest_url
        .clone()
        .or_else(|| std::env::var("BRIDGE_UPDATE_URL").ok())
        .filter(|s| !s.trim().is_empty());
    let allow_loopback = manifest_override
        .as_deref()
        .and_then(|u| Url::parse(u).ok())
        .is_some_and(|u| is_loopback_host(u.host_str()));

    let outcome = execute_update(
        &current,
        opts.channel,
        opts.download,
        manifest_override.as_deref(),
        allow_loopback,
        pubkey,
        opts.out_dir.as_deref(),
    )
    .await?;

    if opts.install
        && outcome.update_available
        && let Some(path) = &outcome.downloaded_path
    {
        apply_downloaded_installer(path)?;
    }

    if opts.as_json {
        println!(
            "{}",
            json!({
                "current_version": outcome.current_version,
                "remote_version": outcome.remote_version,
                "update_available": outcome.update_available,
                "installed": opts.install && outcome.update_available && outcome.downloaded_path.is_some(),
                "channel": outcome.channel,
                "asset": outcome.asset_name,
                "downloaded_path": outcome.downloaded_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                "sha256": outcome.sha256,
                "html_url": outcome.html_url,
                "notes": outcome.notes,
            })
        );
    } else if !outcome.update_available {
        println!(
            "Bridge {} is up to date (channel: {}, latest: {}).",
            outcome.current_version, outcome.channel, outcome.remote_version
        );
    } else if let Some(path) = &outcome.downloaded_path {
        println!(
            "Downloaded Bridge {} ({}) -> {}",
            outcome.remote_version,
            outcome.asset_name.as_deref().unwrap_or("package"),
            path.display()
        );
        if let Some(sha) = &outcome.sha256 {
            println!("SHA-256 verified: {sha}");
        }
        if opts.install {
            println!("In-place update started; Bridge will relaunch automatically.");
        }
    } else {
        println!(
            "Update available: {} -> {} (channel: {})",
            outcome.current_version, outcome.remote_version, outcome.channel
        );
        if let Some(asset) = &outcome.asset_name {
            println!("Package: {asset}");
        }
        if !outcome.html_url.is_empty() {
            println!("Release: {}", outcome.html_url);
        }
        println!("Run `bridge update --install` to download, verify, and update in place.");
    }
    Ok(())
}

fn apply_downloaded_installer(file_path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let root = std::env::var_os("SystemRoot")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let ps_exe = root
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");

        // Locate existing desktop installation directory so NSIS updates strictly in place.
        let install_app = [
            std::env::var_os("ProgramFiles")
                .map(|p| PathBuf::from(p).join("Bridge").join("bridge-app.exe")),
            std::env::var_os("LOCALAPPDATA")
                .map(|p| PathBuf::from(p).join("Bridge").join("bridge-app.exe")),
            std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(|d| d.join("bridge-app.exe"))),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.is_file());

        let script = "\
$inst = $env:BRIDGE_INSTALLER_PATH; \
$app = $env:BRIDGE_RELAUNCH_EXE; \
$dir = $env:BRIDGE_INSTALL_DIR; \
Get-Process -Name 'bridge-app','bridged' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue; \
Start-Sleep -Milliseconds 350; \
if ($inst -and (Test-Path -LiteralPath $inst)) { \
  $needAdmin = $false; \
  if ($dir -and (Test-Path -LiteralPath $dir)) { \
    try { \
      $probe = Join-Path $dir ('.bridge-write-test-' + $PID); \
      [System.IO.File]::WriteAllText($probe, ''); \
      Remove-Item -LiteralPath $probe -Force -ErrorAction SilentlyContinue \
    } catch { $needAdmin = $true } \
  }; \
  $scope = if ($needAdmin) { '/ALLUSERS' } else { '/CURRENTUSER' }; \
  $argStr = if ($dir) { \"/S /UPDATE $scope /D=$dir\" } else { \"/S /UPDATE $scope\" }; \
  if ($needAdmin) { \
    Start-Process -FilePath $inst -ArgumentList $argStr -Verb RunAs -Wait \
  } else { \
    Start-Process -FilePath $inst -ArgumentList $argStr -Wait -WindowStyle Hidden \
  }; \
  try { \
    $sig = '[DllImport(\"shell32.dll\")] public static extern void SHChangeNotify(int e, uint f, IntPtr i1, IntPtr i2);'; \
    $sh = Add-Type -MemberDefinition $sig -Name 'BridgeCliIconRefresh' -Namespace 'BridgeUpd' -PassThru -ErrorAction SilentlyContinue; \
    if ($sh) { $sh::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero) } \
  } catch {}; \
  if ($app -and (Test-Path -LiteralPath $app)) { Start-Process -FilePath $app } \
}";
        let encoded = encode_ps_utf16le_base64(script);
        let mut cmd = Command::new(ps_exe);
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &encoded,
        ])
        .env("BRIDGE_INSTALLER_PATH", file_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
        if let Some(app) = install_app {
            if let Some(dir) = app.parent() {
                cmd.env("BRIDGE_INSTALL_DIR", dir);
            }
            cmd.env("BRIDGE_RELAUNCH_EXE", app);
        }
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("cannot start silent Windows installer: {e}"))
    }
    #[cfg(target_os = "macos")]
    {
        use std::process::{Command, Stdio};
        Command::new("open")
            .arg("--")
            .arg(file_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("cannot open installer: {e}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::process::{Command, Stdio};
        Command::new("xdg-open")
            .arg(file_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("cannot open package: {e}"))
    }
}

#[cfg(windows)]
fn encode_ps_utf16le_base64(script: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut data = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        data.extend_from_slice(&unit.to_le_bytes());
    }
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub(crate) async fn execute_update(
    current_version: &str,
    channel: Channel,
    download: bool,
    manifest_override: Option<&str>,
    allow_loopback: bool,
    public_key: Option<[u8; 32]>,
    out_dir: Option<&Path>,
) -> Result<UpdateOutcome, String> {
    install_rustls_provider();
    let client = build_client(allow_loopback)?;
    let manifest_url =
        resolve_manifest_url(&client, channel, manifest_override, allow_loopback).await?;

    let resp = client
        .get(manifest_url.clone())
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("cannot fetch update manifest: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("update manifest returned HTTP {}", resp.status()));
    }
    let body = read_bounded_bytes(resp, MAX_MANIFEST_BYTES, "update manifest").await?;

    if let Some(pk) = public_key {
        let mut sig_url = manifest_url.clone();
        sig_url.set_path(&format!("{}.sig", sig_url.path()));
        if !is_allowed_download_url(&sig_url, allow_loopback) {
            return Err("manifest signature URL host is not allowed".into());
        }
        let sig_resp = client
            .get(sig_url)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| format!("cannot fetch manifest signature: {e}"))?;
        if !sig_resp.status().is_success() {
            return Err(format!(
                "manifest signature returned HTTP {}",
                sig_resp.status()
            ));
        }
        let sig_bytes =
            read_bounded_bytes(sig_resp, MAX_SIGNATURE_BYTES, "manifest signature").await?;
        let sig_text = std::str::from_utf8(&sig_bytes)
            .map_err(|_| "manifest signature is not valid UTF-8".to_owned())?;
        verify_manifest_signature(&body, sig_text, &pk)?;
    }

    let manifest: UpdateManifest =
        serde_json::from_slice(&body).map_err(|e| format!("invalid update manifest JSON: {e}"))?;
    let current = parse_version(current_version)
        .ok_or_else(|| format!("invalid current version: {current_version}"))?;
    let candidate = parse_version(&manifest.version)
        .ok_or_else(|| format!("invalid remote version: {}", manifest.version))?;
    let update_available =
        candidate > current && (channel == Channel::Beta || candidate.pre.is_empty());

    let asset = select_current_asset(&manifest.assets);
    if !update_available || !download {
        return Ok(UpdateOutcome {
            current_version: current_version.to_owned(),
            remote_version: candidate.to_string(),
            update_available,
            channel: channel.as_str().to_owned(),
            asset_name: asset.map(|a| a.name.clone()),
            downloaded_path: None,
            sha256: asset.and_then(|a| normalize_sha256(&a.sha256)),
            html_url: manifest.html_url,
            notes: manifest.notes,
        });
    }

    let asset =
        asset.ok_or_else(|| format!("no update package found for {}", std::env::consts::OS))?;
    if !is_safe_asset_name(&asset.name) {
        return Err("unsafe asset filename in update manifest".into());
    }
    let expected_sha = normalize_sha256(&asset.sha256)
        .ok_or_else(|| format!("invalid SHA-256 checksum for {}", asset.name))?;
    let asset_url = Url::parse(&asset.url).map_err(|e| format!("invalid asset URL: {e}"))?;
    if !is_allowed_download_url(&asset_url, allow_loopback) {
        return Err("asset URL host is not allowed".into());
    }

    let target_dir = out_dir.map(PathBuf::from).unwrap_or_else(|| {
        default_cache_dir()
            .join("bridge")
            .join("updates")
            .join(candidate.to_string())
    });
    std::fs::create_dir_all(&target_dir)
        .map_err(|e| format!("cannot create download directory: {e}"))?;
    let final_path = target_dir.join(&asset.name);
    if final_path.is_file() && file_sha256_hex(&final_path).is_ok_and(|got| got == expected_sha) {
        return Ok(UpdateOutcome {
            current_version: current_version.to_owned(),
            remote_version: candidate.to_string(),
            update_available: true,
            channel: channel.as_str().to_owned(),
            asset_name: Some(asset.name.clone()),
            downloaded_path: Some(final_path),
            sha256: Some(expected_sha),
            html_url: manifest.html_url,
            notes: manifest.notes,
        });
    }

    let part_path = target_dir.join(format!("{}.part", asset.name));
    let mut existing_len = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
    if existing_len > 0 {
        if asset.size.is_some_and(|sz| existing_len == sz) {
            if file_sha256_hex(&part_path).is_ok_and(|got| got == expected_sha) {
                std::fs::rename(&part_path, &final_path)
                    .map_err(|e| format!("cannot finalize downloaded file: {e}"))?;
                return Ok(UpdateOutcome {
                    current_version: current_version.to_owned(),
                    remote_version: candidate.to_string(),
                    update_available: true,
                    channel: channel.as_str().to_owned(),
                    asset_name: Some(asset.name.clone()),
                    downloaded_path: Some(final_path),
                    sha256: Some(expected_sha),
                    html_url: manifest.html_url,
                    notes: manifest.notes,
                });
            }
            let _ = std::fs::remove_file(&part_path);
            existing_len = 0;
        } else if asset.size.is_some_and(|sz| existing_len > sz) {
            let _ = std::fs::remove_file(&part_path);
            existing_len = 0;
        }
    }

    let mut resp = {
        let mut req = client.get(asset_url.clone());
        if existing_len > 0 {
            req = req.header(header::RANGE, format!("bytes={existing_len}-"));
        }
        req.send()
            .await
            .map_err(|e| format!("cannot download update: {e}"))?
    };

    let mut resume = false;
    if resp.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        let _ = std::fs::remove_file(&part_path);
        resp = client
            .get(asset_url.clone())
            .send()
            .await
            .map_err(|e| format!("cannot download update after 416 fallback: {e}"))?;
    } else if resp.status() == StatusCode::PARTIAL_CONTENT && existing_len > 0 {
        let range_ok = resp
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|cr| content_range_matches(cr, existing_len, asset.size));
        if range_ok {
            resume = true;
        } else {
            let _ = std::fs::remove_file(&part_path);
            resp = client
                .get(asset_url.clone())
                .send()
                .await
                .map_err(|e| format!("cannot restart update download: {e}"))?;
        }
    }

    if resume {
        if resp.status() != StatusCode::PARTIAL_CONTENT {
            return Err(format!("update resume returned HTTP {}", resp.status()));
        }
    } else if resp.status() != StatusCode::OK {
        return Err(format!("update download returned HTTP {}", resp.status()));
    }

    if asset.size.is_some_and(|sz| sz > MAX_ASSET_BYTES) {
        return Err("update asset size exceeds safety limit".into());
    }
    let max_allowed = asset
        .size
        .map(|sz| sz.min(MAX_ASSET_BYTES))
        .unwrap_or(MAX_ASSET_BYTES);

    let mut file = if resume {
        tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&part_path)
            .await
            .map_err(|e| format!("cannot open partial file: {e}"))?
    } else {
        tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| format!("cannot create partial file: {e}"))?
    };

    let mut downloaded = if resume { existing_len } else { 0 };
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("download stream interrupted: {e}"))?;
        downloaded = downloaded.saturating_add(bytes.len() as u64);
        if downloaded > max_allowed {
            drop(file);
            let _ = std::fs::remove_file(&part_path);
            return Err("update download exceeded expected size limit".into());
        }
        file.write_all(&bytes)
            .await
            .map_err(|e| format!("cannot write update file: {e}"))?;
    }
    file.flush()
        .await
        .map_err(|e| format!("cannot flush update file: {e}"))?;
    drop(file);

    let actual_sha = file_sha256_hex(&part_path)?;
    if actual_sha != expected_sha {
        let _ = std::fs::remove_file(&part_path);
        return Err("SHA-256 verification failed; downloaded file was discarded".into());
    }
    std::fs::rename(&part_path, &final_path)
        .map_err(|e| format!("cannot finalize downloaded file: {e}"))?;

    Ok(UpdateOutcome {
        current_version: current_version.to_owned(),
        remote_version: candidate.to_string(),
        update_available: true,
        channel: channel.as_str().to_owned(),
        asset_name: Some(asset.name.clone()),
        downloaded_path: Some(final_path),
        sha256: Some(expected_sha),
        html_url: manifest.html_url,
        notes: manifest.notes,
    })
}

async fn resolve_manifest_url(
    client: &reqwest::Client,
    channel: Channel,
    override_url: Option<&str>,
    allow_loopback: bool,
) -> Result<Url, String> {
    let raw = match (channel, override_url) {
        (_, Some(u)) => u,
        (Channel::Stable, None) => DEFAULT_MANIFEST_URL,
        (Channel::Beta, None) => DEFAULT_BETA_RELEASES_URL,
    };
    let parsed = Url::parse(raw).map_err(|e| format!("invalid manifest URL: {e}"))?;
    if !is_allowed_download_url(&parsed, allow_loopback) {
        return Err("update manifest URL host is not allowed".into());
    }
    if channel == Channel::Beta
        && parsed.path().contains("/releases")
        && !parsed.path().ends_with(".json")
    {
        let resp = client
            .get(parsed)
            .header(header::ACCEPT, "application/vnd.github+json")
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| format!("cannot fetch beta releases: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("beta releases returned HTTP {}", resp.status()));
        }
        let bytes = read_bounded_bytes(resp, MAX_MANIFEST_BYTES, "beta releases").await?;
        let entries: Vec<GithubReleaseEntry> = serde_json::from_slice(&bytes)
            .map_err(|e| format!("invalid beta releases JSON: {e}"))?;
        let chosen = entries
            .into_iter()
            .filter(|r| !r.draft)
            .filter_map(|r| {
                let ver = parse_version(&r.tag_name)?;
                let url = r
                    .assets
                    .into_iter()
                    .find(|a| a.name == "update.json")
                    .map(|a| a.browser_download_url)?;
                Some((ver, url))
            })
            .max_by(|a, b| a.0.cmp(&b.0))
            .ok_or_else(|| "no beta release with update.json found".to_owned())?;
        let resolved =
            Url::parse(&chosen.1).map_err(|e| format!("invalid beta manifest URL: {e}"))?;
        if !is_allowed_download_url(&resolved, allow_loopback) {
            return Err("beta manifest URL host is not allowed".into());
        }
        return Ok(resolved);
    }
    Ok(parsed)
}

fn install_rustls_provider() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn build_client(allow_loopback: bool) -> Result<reqwest::Client, String> {
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            return attempt.error("too many redirects");
        }
        if !is_allowed_download_url(attempt.url(), allow_loopback) {
            return attempt.error("redirect to disallowed host");
        }
        attempt.follow()
    });
    reqwest::Client::builder()
        .user_agent(concat!("BridgeCLI/", env!("CARGO_PKG_VERSION")))
        .redirect(policy)
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("cannot build HTTP client: {e}"))
}

fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1" | "localhost" | "::1"))
}

async fn read_bounded_bytes(
    resp: reqwest::Response,
    max_bytes: usize,
    label: &str,
) -> Result<Vec<u8>, String> {
    if resp.content_length().is_some_and(|n| n > max_bytes as u64) {
        return Err(format!("{label} is too large"));
    }
    let mut out = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("cannot read {label}: {e}"))?;
        if out.len().saturating_add(bytes.len()) > max_bytes {
            return Err(format!("{label} is too large"));
        }
        out.extend_from_slice(&bytes);
    }
    Ok(out)
}

fn content_range_matches(
    header_val: &str,
    expected_start: u64,
    expected_total: Option<u64>,
) -> bool {
    let trimmed = header_val.trim();
    if trimmed.len() < 6 || !trimmed[..6].eq_ignore_ascii_case("bytes ") {
        return false;
    }
    let rest = trimmed[6..].trim();
    let Some((range_part, total_part)) = rest.split_once('/') else {
        return false;
    };
    let Some((start_str, end_str)) = range_part.split_once('-') else {
        return false;
    };
    let Ok(start) = start_str.trim().parse::<u64>() else {
        return false;
    };
    let Ok(end) = end_str.trim().parse::<u64>() else {
        return false;
    };
    if start != expected_start || end < start {
        return false;
    }
    let total_str = total_part.trim();
    if total_str != "*" {
        let Ok(total) = total_str.parse::<u64>() else {
            return false;
        };
        if end >= total {
            return false;
        }
        if let Some(exp_total) = expected_total
            && total != exp_total
        {
            return false;
        }
    }
    true
}

fn is_allowed_download_url(url: &Url, allow_loopback: bool) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    if allow_loopback && url.scheme() == "http" && is_loopback_host(Some(lower.as_str())) {
        return true;
    }
    url.scheme() == "https"
        && ALLOWED_HOSTS.contains(&lower.as_str())
        && url.port().is_none_or(|p| p == 443)
}

fn parse_version(raw: &str) -> Option<Version> {
    Version::parse(raw.trim().trim_start_matches('v')).ok()
}

fn normalize_sha256(raw: &str) -> Option<String> {
    let s = raw.trim().to_ascii_lowercase();
    (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}

fn is_safe_asset_name(name: &str) -> bool {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains('\0') {
        return false;
    }
    let mut comps = Path::new(name).components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}

fn arch_matches(name: &str, arch: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    match arch {
        "x86_64" => lower.contains("x64") || lower.contains("x86_64") || lower.contains("amd64"),
        "aarch64" => lower.contains("aarch64") || lower.contains("arm64"),
        _ => true,
    }
}

fn select_current_asset(assets: &[ManifestAsset]) -> Option<&ManifestAsset> {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let pick_ext = |ext: &str| {
        assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with(ext) && arch_matches(&a.name, arch))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with(ext))
            })
    };
    match os {
        "windows" => pick_ext("-setup.exe")
            .or_else(|| pick_ext(".exe"))
            .or_else(|| pick_ext(".msi"))
            .or_else(|| pick_ext(".zip")),
        "macos" => pick_ext(".dmg").or_else(|| pick_ext(".tar.gz")),
        "linux" => pick_ext(".appimage")
            .or_else(|| pick_ext(".deb"))
            .or_else(|| pick_ext(".rpm"))
            .or_else(|| pick_ext(".tar.gz")),
        _ => None,
    }
}

fn decode_hex(raw: &str) -> Option<Vec<u8>> {
    let s = raw.trim();
    let (pairs, rem) = s.as_bytes().as_chunks::<2>();
    if !rem.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let hi = match pair[0] {
            b'0'..=b'9' => pair[0] - b'0',
            b'a'..=b'f' => pair[0] - b'a' + 10,
            b'A'..=b'F' => pair[0] - b'A' + 10,
            _ => return None,
        };
        let lo = match pair[1] {
            b'0'..=b'9' => pair[1] - b'0',
            b'a'..=b'f' => pair[1] - b'a' + 10,
            b'A'..=b'F' => pair[1] - b'A' + 10,
            _ => return None,
        };
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn decode_ed25519_pubkey(raw: &str) -> Option<[u8; 32]> {
    decode_hex(raw)?.try_into().ok()
}

fn verify_manifest_signature(
    manifest_bytes: &[u8],
    sig_text: &str,
    public_key: &[u8; 32],
) -> Result<(), String> {
    let sig = decode_hex(sig_text)
        .filter(|b| b.len() == 64)
        .ok_or_else(|| "invalid Ed25519 signature encoding".to_owned())?;
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(manifest_bytes, &sig)
        .map_err(|_| "manifest Ed25519 signature verification failed".to_owned())
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

fn file_sha256_hex(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("cannot open file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("cannot read file: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(to_hex(&hasher.finalize()))
}

fn default_cache_dir() -> PathBuf {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library").join("Caches"))
            .unwrap_or_else(std::env::temp_dir)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(std::env::temp_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn cli_update_check_and_download_with_range_resume() {
        let dir = std::env::temp_dir().join(format!("bridge-cli-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let payload = b"cli-update-installer-bytes-1234567890".to_vec();
        let hash = to_hex(&Sha256::digest(&payload));
        let asset_name = if cfg!(windows) {
            "Bridge_0.2.0_x64-setup.exe"
        } else if cfg!(target_os = "macos") {
            "Bridge_0.2.0_aarch64.dmg"
        } else {
            "Bridge_0.2.0_amd64.AppImage"
        };

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let base = format!("http://{addr}");
        let manifest = serde_json::json!({
            "version": "0.2.0",
            "tag": "v0.2.0",
            "html_url": format!("{base}/release"),
            "notes": "CLI test",
            "assets": [{
                "name": asset_name,
                "url": format!("{base}/asset"),
                "size": payload.len(),
                "sha256": hash,
            }]
        })
        .to_string();
        let data = payload.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    break;
                };
                let m = manifest.clone();
                let d = data.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");
                    if first.contains("/update.json") {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            m.len()
                        );
                        let _ = s.write_all(head.as_bytes()).await;
                        let _ = s.write_all(m.as_bytes()).await;
                    } else {
                        let offset: usize = req
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.eq_ignore_ascii_case("range").then(|| {
                                    v.trim()
                                        .trim_start_matches("bytes=")
                                        .trim_end_matches('-')
                                        .parse::<usize>()
                                        .unwrap_or(0)
                                })
                            })
                            .unwrap_or(0);
                        if offset > 0 && offset < d.len() {
                            let slice = &d[offset..];
                            let head = format!(
                                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {offset}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                d.len() - 1,
                                d.len(),
                                slice.len()
                            );
                            let _ = s.write_all(head.as_bytes()).await;
                            let _ = s.write_all(slice).await;
                        } else {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                d.len()
                            );
                            let _ = s.write_all(head.as_bytes()).await;
                            let _ = s.write_all(&d).await;
                        }
                    }
                });
            }
        });

        let check = execute_update(
            "0.1.0",
            Channel::Stable,
            false,
            Some(&format!("{base}/update.json")),
            true,
            None,
            Some(&dir),
        )
        .await
        .expect("check");
        assert!(check.update_available);
        assert!(check.downloaded_path.is_none());

        // Seed partial file to exercise Range 206 resume.
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join(format!("{asset_name}.part")), &payload[..8]).expect("seed");

        let dl = execute_update(
            "0.1.0",
            Channel::Stable,
            true,
            Some(&format!("{base}/update.json")),
            true,
            None,
            Some(&dir),
        )
        .await
        .expect("download");
        let saved = dl.downloaded_path.expect("path");
        assert_eq!(std::fs::read(&saved).expect("read"), payload);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_updater_validates_content_range_and_download_urls() {
        assert!(content_range_matches("bytes 8-34/35", 8, Some(35)));
        assert!(!content_range_matches("bytes 0-34/35", 8, Some(35)));
        assert!(!content_range_matches("bytes 8-34/99", 8, Some(35)));
        assert!(!content_range_matches("invalid", 8, Some(35)));

        assert!(is_allowed_download_url(
            &Url::parse(
                "https://github.com/LitrumCoder/Bridge/releases/latest/download/update.json"
            )
            .expect("url"),
            false
        ));
        assert!(!is_allowed_download_url(
            &Url::parse(
                "http://github.com/LitrumCoder/Bridge/releases/latest/download/update.json"
            )
            .expect("url"),
            false
        ));
        assert!(!is_allowed_download_url(
            &Url::parse("https://user@github.com/file.exe").expect("url"),
            false
        ));
        assert!(!is_allowed_download_url(
            &Url::parse("https://github.com:8443/file.exe").expect("url"),
            false
        ));
    }
}
