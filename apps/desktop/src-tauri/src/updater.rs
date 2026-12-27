//! Background GitHub Releases auto-updater using static `update.json`, strict HTTPS host
//! allowlist, HTTP `Range` (`206 Partial Content`) download resume, `ETag`/`304 Not Modified`,
//! Stable/Beta channels, optional Ed25519 manifest signature (`update.json.sig` via `ring`),
//! and mandatory full-file SHA-256 verification before launching installers.

use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::{StatusCode, Url, header};
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/LitrumCoder/Bridge/releases/latest/download/update.json";
pub const DEFAULT_BETA_RELEASES_URL: &str =
    "https://api.github.com/repos/LitrumCoder/Bridge/releases?per_page=10";
pub const UPDATE_EVENT: &str = "update-status";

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
const PROGRESS_THROTTLE: Duration = Duration::from_millis(200);

/// Injection-free seamless in-place NSIS upgrade + icon cache refresh + safe relaunch script:
/// paths and PID are passed strictly via environment variables (`BRIDGE_INSTALLER_PATH`,
/// `BRIDGE_RELAUNCH_EXE`, `BRIDGE_INSTALL_DIR`, `BRIDGE_PARENT_PID`).
#[cfg(any(windows, test))]
const SILENT_NSIS_RELAUNCH_SCRIPT: &str = "\
$inst = $env:BRIDGE_INSTALLER_PATH; \
$app = $env:BRIDGE_RELAUNCH_EXE; \
$dir = $env:BRIDGE_INSTALL_DIR; \
$ppid = 0; [void][int]::TryParse($env:BRIDGE_PARENT_PID, [ref]$ppid); \
if ($ppid -gt 0) { \
  $deadline = (Get-Date).AddSeconds(10); \
  while ((Get-Date) -lt $deadline) { \
    if (-not (Get-Process -Id $ppid -ErrorAction SilentlyContinue)) { break }; \
    Start-Sleep -Milliseconds 150 \
  } \
}; \
if ($dir) { \
  Get-Process -Name 'bridged' -ErrorAction SilentlyContinue | Where-Object { \
    try { $_.Path -and $_.Path.StartsWith($dir, [System.StringComparison]::OrdinalIgnoreCase) } catch { $false } \
  } | Stop-Process -Force -ErrorAction SilentlyContinue; \
  Start-Sleep -Milliseconds 250 \
}; \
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
  $ok = $false; \
  try { \
    $p = if ($needAdmin) { \
      Start-Process -FilePath $inst -ArgumentList $argStr -Verb RunAs -Wait -PassThru \
    } else { \
      Start-Process -FilePath $inst -ArgumentList $argStr -Wait -WindowStyle Hidden -PassThru \
    }; \
    if ($p -and $p.ExitCode -eq 0) { $ok = $true } \
  } catch { $ok = $false }; \
  if ($ok) { \
    try { \
      $sig = '[DllImport(\"shell32.dll\")] public static extern void SHChangeNotify(int e, uint f, IntPtr i1, IntPtr i2);'; \
      $sh = Add-Type -MemberDefinition $sig -Name 'BridgeShellIconRefresh' -Namespace 'BridgeUpd' -PassThru -ErrorAction SilentlyContinue; \
      if ($sh) { $sh::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero) } \
    } catch {} \
  }; \
  if ($app -and (Test-Path -LiteralPath $app)) { \
    Start-Process -FilePath $app \
  } \
}";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate {
        current: String,
    },
    Downloading {
        version: String,
        asset: String,
        downloaded: u64,
        total: Option<u64>,
        #[serde(default)]
        bytes_per_sec: Option<u64>,
        #[serde(default)]
        eta_secs: Option<u64>,
        notes: String,
        html_url: String,
    },
    Ready {
        version: String,
        asset: String,
        file_path: String,
        sha256: String,
        notes: String,
        html_url: String,
    },
    Installing {
        version: String,
    },
    Error {
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub assets: Vec<ManifestAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestAsset {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub size: Option<u64>,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseEntry {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedPrefs {
    #[serde(default = "default_true")]
    auto_update: bool,
    #[serde(default)]
    channel: UpdateChannel,
    #[serde(default)]
    skip_version: Option<String>,
    #[serde(default)]
    last_etag: Option<String>,
    #[serde(default)]
    last_etag_url: Option<String>,
}

impl Default for PersistedPrefs {
    fn default() -> Self {
        Self {
            auto_update: true,
            channel: UpdateChannel::Stable,
            skip_version: None,
            last_etag: None,
            last_etag_url: None,
        }
    }
}

fn default_true() -> bool {
    true
}

struct Inner {
    state: UpdateState,
    prefs: PersistedPrefs,
    in_progress: bool,
}

#[derive(Clone)]
pub struct Updater {
    inner: Arc<Mutex<Inner>>,
    current_version: String,
    manifest_url: String,
    beta_url: String,
    manifest_url_overridden: bool,
    allow_loopback: bool,
    public_key: Option<[u8; 32]>,
    config_path: PathBuf,
    cache_dir: PathBuf,
}

impl Updater {
    pub fn new() -> Self {
        let current_version = env!("CARGO_PKG_VERSION").to_owned();
        let override_url = std::env::var("BRIDGE_UPDATE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let beta_override = std::env::var("BRIDGE_BETA_UPDATE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let allow_loopback = override_url
            .as_deref()
            .or(beta_override.as_deref())
            .and_then(|u| Url::parse(u).ok())
            .is_some_and(|u| is_loopback_host(u.host_str()));
        let manifest_url_overridden = override_url.is_some();
        let manifest_url = override_url.unwrap_or_else(|| DEFAULT_MANIFEST_URL.to_owned());
        let beta_url = beta_override.unwrap_or_else(|| DEFAULT_BETA_RELEASES_URL.to_owned());
        // Prefer compile-time pinned public key; ignore empty runtime overrides so an empty
        // env var cannot silently disable Ed25519 signature verification.
        let public_key = option_env!("BRIDGE_UPDATE_PUBKEY")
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
        let config_path = default_config_dir().join("bridge").join("updater.json");
        let cache_dir = default_cache_dir().join("bridge").join("updates");
        let mut u = Self::with_paths(
            current_version,
            manifest_url,
            allow_loopback,
            config_path,
            cache_dir,
        );
        u.beta_url = beta_url;
        u.manifest_url_overridden = manifest_url_overridden;
        u.public_key = public_key;
        u
    }

    pub fn with_paths(
        current_version: String,
        manifest_url: String,
        allow_loopback: bool,
        config_path: PathBuf,
        cache_dir: PathBuf,
    ) -> Self {
        let prefs = load_prefs(&config_path);
        cleanup_old_cache(&cache_dir, &current_version);
        let manifest_url_overridden = manifest_url != DEFAULT_MANIFEST_URL;
        Self {
            inner: Arc::new(Mutex::new(Inner {
                state: UpdateState::Idle,
                prefs,
                in_progress: false,
            })),
            current_version,
            beta_url: DEFAULT_BETA_RELEASES_URL.to_owned(),
            manifest_url,
            manifest_url_overridden,
            allow_loopback,
            public_key: None,
            config_path,
            cache_dir,
        }
    }

    #[allow(dead_code)]
    pub fn with_beta_url(mut self, beta_url: String) -> Self {
        self.beta_url = beta_url;
        self
    }

    #[allow(dead_code)]
    pub fn with_public_key(mut self, public_key: [u8; 32]) -> Self {
        self.public_key = Some(public_key);
        self
    }

    pub fn current_version(&self) -> String {
        self.current_version.clone()
    }

    pub fn status(&self) -> UpdateState {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .state
            .clone()
    }

    pub fn auto_update(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .prefs
            .auto_update
    }

    pub fn set_auto_update(&self, enabled: bool) -> Result<(), String> {
        let prefs = {
            let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            inner.prefs.auto_update = enabled;
            inner.prefs.clone()
        };
        save_prefs(&self.config_path, &prefs)
    }

    pub fn channel(&self) -> UpdateChannel {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .prefs
            .channel
    }

    pub fn set_channel(&self, channel: UpdateChannel) -> Result<(), String> {
        let prefs = {
            let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            if inner.prefs.channel != channel {
                inner.prefs.channel = channel;
                inner.prefs.last_etag = None;
                inner.prefs.last_etag_url = None;
            }
            inner.prefs.clone()
        };
        save_prefs(&self.config_path, &prefs)
    }

    pub fn skip_version(&self) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .prefs
            .skip_version
            .clone()
    }

    pub fn set_skip_version(&self, version: Option<String>) -> Result<(), String> {
        let normalized = version
            .map(|v| v.trim().trim_start_matches('v').to_owned())
            .filter(|v| !v.is_empty());
        let prefs = {
            let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            inner.prefs.skip_version = normalized.clone();
            if let Some(skip) = &normalized
                && matches!(&inner.state, UpdateState::Ready { version, .. } if version == skip)
            {
                inner.state = UpdateState::UpToDate {
                    current: self.current_version.clone(),
                };
            }
            inner.prefs.clone()
        };
        save_prefs(&self.config_path, &prefs)
    }

    fn set_state(&self, app: Option<&AppHandle>, state: UpdateState) {
        {
            let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            inner.state = state.clone();
        }
        if let Some(handle) = app {
            let _ = handle.emit(UPDATE_EVENT, state);
        }
    }

    fn try_begin(&self) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.in_progress {
            return false;
        }
        inner.in_progress = true;
        true
    }

    fn finish(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.in_progress = false;
    }

    fn stored_etag_for(&self, url: &str) -> Option<String> {
        let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.prefs.last_etag_url.as_deref() == Some(url) {
            inner.prefs.last_etag.clone()
        } else {
            None
        }
    }

    fn store_etag(&self, url: &str, etag: Option<String>) {
        let prefs = {
            let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            inner.prefs.last_etag = etag;
            inner.prefs.last_etag_url = Some(url.to_owned());
            inner.prefs.clone()
        };
        let _ = save_prefs(&self.config_path, &prefs);
    }

    pub async fn check_and_download(
        &self,
        app: Option<&AppHandle>,
        silent_errors: bool,
    ) -> UpdateState {
        if !self.try_begin() {
            return self.status();
        }
        let prev_ready = match self.status() {
            r @ UpdateState::Ready { .. } => Some(r),
            _ => None,
        };
        let result = self.run_check_and_download(app, prev_ready).await;
        let next = match result {
            Ok(state) => state,
            Err(err) if silent_errors => {
                let _ = err;
                UpdateState::Idle
            }
            Err(message) => UpdateState::Error { message },
        };
        self.set_state(app, next.clone());
        self.finish();
        next
    }

    /// Background check variant that returns `Err` on transient network failures so the
    /// scheduler can apply exponential backoff while still keeping silent UI state.
    pub async fn background_check(&self, app: Option<&AppHandle>) -> Result<UpdateState, String> {
        if !self.try_begin() {
            return Ok(self.status());
        }
        let prev_ready = match self.status() {
            r @ UpdateState::Ready { .. } => Some(r),
            _ => None,
        };
        let result = self.run_check_and_download(app, prev_ready).await;
        match &result {
            Ok(state) => self.set_state(app, state.clone()),
            Err(_) => self.set_state(app, UpdateState::Idle),
        }
        self.finish();
        result
    }

    async fn resolve_manifest_url(
        &self,
        client: &reqwest::Client,
        channel: UpdateChannel,
    ) -> Result<Url, String> {
        let raw_url = match channel {
            UpdateChannel::Stable => self.manifest_url.clone(),
            UpdateChannel::Beta => {
                if self.beta_url != DEFAULT_BETA_RELEASES_URL || !self.manifest_url_overridden {
                    self.beta_url.clone()
                } else {
                    self.manifest_url.clone()
                }
            }
        };
        let parsed =
            Url::parse(&raw_url).map_err(|e| format!("invalid update manifest URL: {e}"))?;
        if !is_allowed_download_url(&parsed, self.allow_loopback) {
            return Err("update manifest URL host is not allowed".into());
        }
        if channel == UpdateChannel::Beta
            && (parsed.path().contains("/releases") && !parsed.path().ends_with(".json"))
        {
            let resp = client
                .get(parsed)
                .header(header::ACCEPT, "application/vnd.github+json")
                .timeout(Duration::from_secs(20))
                .send()
                .await
                .map_err(|e| format!("cannot fetch beta releases list: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!(
                    "beta releases endpoint returned HTTP {}",
                    resp.status()
                ));
            }
            let bytes =
                read_bounded_bytes(resp, MAX_MANIFEST_BYTES, "beta releases payload").await?;
            let entries: Vec<GithubReleaseEntry> = serde_json::from_slice(&bytes)
                .map_err(|e| format!("invalid beta releases JSON: {e}"))?;
            let chosen = entries
                .into_iter()
                .filter(|r| !r.draft)
                .filter_map(|r| {
                    let ver = parse_version(&r.tag_name)?;
                    let asset_url = r
                        .assets
                        .into_iter()
                        .find(|a| a.name == "update.json")
                        .map(|a| a.browser_download_url)?;
                    Some((ver, r.prerelease, asset_url))
                })
                .max_by(|a, b| a.0.cmp(&b.0))
                .ok_or_else(|| "no beta release with update.json found".to_owned())?;
            let resolved = Url::parse(&chosen.2)
                .map_err(|e| format!("invalid beta manifest asset URL: {e}"))?;
            if !is_allowed_download_url(&resolved, self.allow_loopback) {
                return Err("beta manifest asset URL host is not allowed".into());
            }
            return Ok(resolved);
        }
        Ok(parsed)
    }

    async fn run_check_and_download(
        &self,
        app: Option<&AppHandle>,
        prev_ready: Option<UpdateState>,
    ) -> Result<UpdateState, String> {
        self.set_state(app, UpdateState::Checking);
        install_rustls_provider();
        let client = build_client(self.allow_loopback)?;
        let channel = self.channel();
        let skip_version = self.skip_version();

        let manifest_url = self.resolve_manifest_url(&client, channel).await?;
        let manifest_url_str = manifest_url.as_str().to_owned();

        let mut req = client
            .get(manifest_url.clone())
            .timeout(Duration::from_secs(20));
        if let Some(etag) = self.stored_etag_for(&manifest_url_str) {
            req = req.header(header::IF_NONE_MATCH, etag);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("cannot fetch update manifest: {e}"))?;

        if resp.status() == StatusCode::NOT_MODIFIED {
            if let Some(UpdateState::Ready {
                ref version,
                ref file_path,
                ..
            }) = prev_ready
                && skip_version.as_deref() != Some(version.as_str())
                && Path::new(file_path).is_file()
            {
                return Ok(prev_ready.unwrap_or(UpdateState::UpToDate {
                    current: self.current_version.clone(),
                }));
            }
            return Ok(UpdateState::UpToDate {
                current: self.current_version.clone(),
            });
        }

        if !resp.status().is_success() {
            return Err(format!("update manifest returned HTTP {}", resp.status()));
        }
        let new_etag = resp
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = read_bounded_bytes(resp, MAX_MANIFEST_BYTES, "update manifest").await?;

        // Optional Ed25519 signature verification (`update.json.sig`) when a public key is configured.
        if let Some(pubkey) = self.public_key {
            let sig_url = manifest_sig_url(&manifest_url)?;
            if !is_allowed_download_url(&sig_url, self.allow_loopback) {
                return Err("update manifest signature URL host is not allowed".into());
            }
            let sig_resp = client
                .get(sig_url)
                .timeout(Duration::from_secs(20))
                .send()
                .await
                .map_err(|e| format!("cannot fetch update manifest signature: {e}"))?;
            if !sig_resp.status().is_success() {
                return Err(format!(
                    "update manifest signature returned HTTP {}",
                    sig_resp.status()
                ));
            }
            let sig_bytes =
                read_bounded_bytes(sig_resp, MAX_SIGNATURE_BYTES, "update manifest signature")
                    .await?;
            let sig_text = std::str::from_utf8(&sig_bytes)
                .map_err(|_| "update manifest signature is not valid UTF-8".to_owned())?;
            verify_manifest_signature(&body, sig_text, &pubkey)?;
        }

        let manifest: UpdateManifest = serde_json::from_slice(&body)
            .map_err(|e| format!("invalid update manifest JSON: {e}"))?;

        if let Some(etag) = new_etag {
            self.store_etag(&manifest_url_str, Some(etag));
        }

        let current = parse_version(&self.current_version)
            .ok_or_else(|| format!("invalid current version: {}", self.current_version))?;
        let candidate = parse_version(&manifest.version)
            .ok_or_else(|| format!("invalid remote version: {}", manifest.version))?;
        if channel == UpdateChannel::Stable && !candidate.pre.is_empty() {
            return Ok(UpdateState::UpToDate {
                current: self.current_version.clone(),
            });
        }
        if candidate <= current {
            return Ok(UpdateState::UpToDate {
                current: self.current_version.clone(),
            });
        }
        if skip_version.as_deref() == Some(candidate.to_string().as_str()) {
            return Ok(UpdateState::UpToDate {
                current: self.current_version.clone(),
            });
        }

        let asset = select_current_asset(&manifest.assets)
            .ok_or_else(|| format!("no update package found for {}", std::env::consts::OS))?;
        let expected_sha = normalize_sha256(&asset.sha256)
            .ok_or_else(|| format!("invalid SHA-256 checksum for {}", asset.name))?;
        if !is_safe_asset_name(&asset.name) {
            return Err("unsafe asset filename in update manifest".into());
        }
        let asset_url =
            Url::parse(&asset.url).map_err(|e| format!("invalid update asset URL: {e}"))?;
        if !is_allowed_download_url(&asset_url, self.allow_loopback) {
            return Err("update asset URL host is not allowed".into());
        }

        let version_dir = self.cache_dir.join(candidate.to_string());
        std::fs::create_dir_all(&version_dir)
            .map_err(|e| format!("cannot create update cache directory: {e}"))?;
        let final_path = version_dir.join(&asset.name);

        if final_path.is_file() && file_sha256_hex(&final_path).is_ok_and(|got| got == expected_sha)
        {
            return Ok(UpdateState::Ready {
                version: candidate.to_string(),
                asset: asset.name.clone(),
                file_path: final_path.to_string_lossy().into_owned(),
                sha256: expected_sha,
                notes: manifest.notes,
                html_url: manifest.html_url,
            });
        }

        let part_path = version_dir.join(format!("{}.part", asset.name));
        let mut existing_len = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
        if existing_len > 0 {
            if asset.size.is_some_and(|sz| existing_len == sz) {
                if file_sha256_hex(&part_path).is_ok_and(|got| got == expected_sha) {
                    std::fs::rename(&part_path, &final_path)
                        .map_err(|e| format!("cannot finalize downloaded update: {e}"))?;
                    return Ok(UpdateState::Ready {
                        version: candidate.to_string(),
                        asset: asset.name.clone(),
                        file_path: final_path.to_string_lossy().into_owned(),
                        sha256: expected_sha,
                        notes: manifest.notes,
                        html_url: manifest.html_url,
                    });
                }
                let _ = std::fs::remove_file(&part_path);
                existing_len = 0;
            } else if asset.size.is_some_and(|sz| existing_len > sz) {
                let _ = std::fs::remove_file(&part_path);
                existing_len = 0;
            }
        }

        let mut download = {
            let mut req = client.get(asset_url.clone());
            if existing_len > 0 {
                req = req.header(header::RANGE, format!("bytes={existing_len}-"));
            }
            req.send()
                .await
                .map_err(|e| format!("cannot download update: {e}"))?
        };

        let mut resume_offset = 0u64;
        if download.status() == StatusCode::RANGE_NOT_SATISFIABLE {
            let _ = std::fs::remove_file(&part_path);
            download = client
                .get(asset_url.clone())
                .send()
                .await
                .map_err(|e| format!("cannot download update after 416 fallback: {e}"))?;
        } else if download.status() == StatusCode::PARTIAL_CONTENT && existing_len > 0 {
            let range_ok = download
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|cr| content_range_matches(cr, existing_len, asset.size));
            if range_ok {
                resume_offset = existing_len;
            } else {
                let _ = std::fs::remove_file(&part_path);
                download = client
                    .get(asset_url.clone())
                    .send()
                    .await
                    .map_err(|e| format!("cannot restart update download: {e}"))?;
            }
        }

        if resume_offset > 0 {
            if download.status() != StatusCode::PARTIAL_CONTENT {
                return Err(format!(
                    "update resume returned unexpected HTTP {}",
                    download.status()
                ));
            }
        } else if download.status() != StatusCode::OK {
            return Err(format!(
                "update download returned HTTP {}",
                download.status()
            ));
        }

        let max_allowed_bytes = asset
            .size
            .map(|sz| sz.min(MAX_ASSET_BYTES))
            .unwrap_or(MAX_ASSET_BYTES);
        if asset.size.is_some_and(|sz| sz > MAX_ASSET_BYTES) {
            return Err("update asset size exceeds safety limit".into());
        }

        let total = asset
            .size
            .or_else(|| {
                download
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_content_range_total)
            })
            .or_else(|| download.content_length().map(|len| len + resume_offset));

        let mut file = if resume_offset > 0 {
            tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part_path)
                .await
                .map_err(|e| format!("cannot open partial update file: {e}"))?
        } else {
            tokio::fs::File::create(&part_path)
                .await
                .map_err(|e| format!("cannot create temp update file: {e}"))?
        };

        let mut downloaded = resume_offset;
        let session_started = Instant::now();
        let mut session_bytes = 0u64;
        let mut last_emit = Instant::now();

        self.set_state(
            app,
            UpdateState::Downloading {
                version: candidate.to_string(),
                asset: asset.name.clone(),
                downloaded,
                total,
                bytes_per_sec: None,
                eta_secs: None,
                notes: manifest.notes.clone(),
                html_url: manifest.html_url.clone(),
            },
        );

        let mut stream = download.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = match chunk {
                Ok(b) => b,
                Err(e) => {
                    // Flush and keep `.part` so the next check resumes via HTTP Range.
                    let _ = file.flush().await;
                    return Err(format!("update stream interrupted: {e}"));
                }
            };
            let chunk_len = bytes.len() as u64;
            downloaded = downloaded.saturating_add(chunk_len);
            if downloaded > max_allowed_bytes {
                drop(file);
                let _ = std::fs::remove_file(&part_path);
                return Err("update download exceeded expected size limit".into());
            }
            if let Err(e) = file.write_all(&bytes).await {
                let _ = file.flush().await;
                return Err(format!("cannot write update file: {e}"));
            }
            session_bytes += chunk_len;
            if last_emit.elapsed() >= PROGRESS_THROTTLE {
                last_emit = Instant::now();
                let (bytes_per_sec, eta_secs) = compute_transfer_metrics(
                    session_bytes,
                    session_started.elapsed(),
                    downloaded,
                    total,
                );
                self.set_state(
                    app,
                    UpdateState::Downloading {
                        version: candidate.to_string(),
                        asset: asset.name.clone(),
                        downloaded,
                        total,
                        bytes_per_sec,
                        eta_secs,
                        notes: manifest.notes.clone(),
                        html_url: manifest.html_url.clone(),
                    },
                );
            }
        }
        if let Err(e) = file.flush().await {
            return Err(format!("cannot flush update file: {e}"));
        }
        drop(file);

        // Mandatory full-file SHA-256 verification across both resumed and new bytes.
        let actual_sha = file_sha256_hex(&part_path)?;
        if actual_sha != expected_sha {
            let _ = std::fs::remove_file(&part_path);
            return Err("SHA-256 verification failed; downloaded file was discarded".into());
        }
        std::fs::rename(&part_path, &final_path)
            .map_err(|e| format!("cannot finalize downloaded update: {e}"))?;

        Ok(UpdateState::Ready {
            version: candidate.to_string(),
            asset: asset.name.clone(),
            file_path: final_path.to_string_lossy().into_owned(),
            sha256: expected_sha,
            notes: manifest.notes,
            html_url: manifest.html_url,
        })
    }

    #[allow(dead_code)]
    pub fn install(&self) -> Result<(), String> {
        self.install_with_options(None, true)
    }

    pub fn install_with_options(
        &self,
        app: Option<&AppHandle>,
        silent: bool,
    ) -> Result<(), String> {
        let (version, file_path, asset, expected_sha) = match self.status() {
            UpdateState::Ready {
                version,
                file_path,
                asset,
                sha256,
                ..
            } => (version, PathBuf::from(file_path), asset, sha256),
            _ => return Err("no downloaded update is ready to install".into()),
        };
        if !file_path.is_file() {
            return Err("downloaded update file is missing".into());
        }
        let actual_sha = file_sha256_hex(&file_path)?;
        if actual_sha != expected_sha {
            return Err("cached update failed SHA-256 check before launch".into());
        }
        self.set_state(app, UpdateState::Installing { version });
        launch_installer(&file_path, &asset, silent)
    }
}

impl Default for Updater {
    fn default() -> Self {
        Self::new()
    }
}

fn compute_transfer_metrics(
    session_bytes: u64,
    elapsed: Duration,
    downloaded: u64,
    total: Option<u64>,
) -> (Option<u64>, Option<u64>) {
    let secs = elapsed.as_secs_f64();
    if secs < 0.05 || session_bytes == 0 {
        return (None, None);
    }
    let bps = (session_bytes as f64 / secs).round() as u64;
    if bps == 0 {
        return (None, None);
    }
    let eta = total.map(|t| t.saturating_sub(downloaded) / bps);
    (Some(bps), eta)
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

fn parse_content_range_total(header_val: &str) -> Option<u64> {
    let (_, total) = header_val.trim().split_once('/')?;
    total.trim().parse::<u64>().ok()
}

pub fn manifest_sig_url(manifest_url: &Url) -> Result<Url, String> {
    let mut sig_url = manifest_url.clone();
    let new_path = format!("{}.sig", sig_url.path());
    sig_url.set_path(&new_path);
    Ok(sig_url)
}

pub fn decode_hex(raw: &str) -> Option<Vec<u8>> {
    let s = raw.trim();
    let (pairs, rem) = s.as_bytes().as_chunks::<2>();
    if !rem.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn decode_ed25519_pubkey(raw: &str) -> Option<[u8; 32]> {
    let bytes = decode_hex(raw)?;
    bytes.try_into().ok()
}

pub fn verify_manifest_signature(
    manifest_bytes: &[u8],
    sig_text: &str,
    public_key: &[u8; 32],
) -> Result<(), String> {
    let sig_bytes = decode_hex(sig_text)
        .filter(|b| b.len() == 64)
        .ok_or_else(|| "invalid Ed25519 signature encoding (expected 128 hex chars)".to_owned())?;
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(manifest_bytes, &sig_bytes)
        .map_err(|_| "update manifest Ed25519 signature verification failed".to_owned())
}

fn install_rustls_provider() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        // ADR-0002 selects `ring` over `aws-lc-rs` (`aws-lc-rs` is banned in `deny.toml`).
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
        .user_agent(concat!("BridgeDesktop/", env!("CARGO_PKG_VERSION")))
        .redirect(policy)
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("cannot create HTTP client: {e}"))
}

fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1" | "localhost" | "::1"))
}

pub fn is_allowed_download_url(url: &Url, allow_loopback: bool) -> bool {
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

pub fn parse_version(raw: &str) -> Option<Version> {
    Version::parse(raw.trim().trim_start_matches('v')).ok()
}

pub fn normalize_sha256(raw: &str) -> Option<String> {
    let s = raw.trim().to_ascii_lowercase();
    (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}

#[allow(dead_code)]
pub fn parse_sha256_sums(text: &str, filename: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        let Some((hash, rest)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let name = rest.trim().trim_start_matches('*');
        if name == filename {
            return normalize_sha256(hash);
        }
    }
    None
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

pub fn select_asset<'a>(
    assets: &'a [ManifestAsset],
    os: &str,
    arch: &str,
    prefer_appimage: bool,
    has_dpkg: bool,
    has_rpm: bool,
) -> Option<&'a ManifestAsset> {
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
            .or_else(|| pick_ext(".msi")),
        "macos" => pick_ext(".dmg"),
        "linux" => {
            if prefer_appimage {
                pick_ext(".appimage")
                    .or_else(|| has_dpkg.then(|| pick_ext(".deb")).flatten())
                    .or_else(|| has_rpm.then(|| pick_ext(".rpm")).flatten())
            } else if has_dpkg {
                pick_ext(".deb")
                    .or_else(|| pick_ext(".appimage"))
                    .or_else(|| has_rpm.then(|| pick_ext(".rpm")).flatten())
            } else if has_rpm {
                pick_ext(".rpm")
                    .or_else(|| pick_ext(".appimage"))
                    .or_else(|| pick_ext(".deb"))
            } else {
                pick_ext(".appimage")
                    .or_else(|| pick_ext(".deb"))
                    .or_else(|| pick_ext(".rpm"))
            }
        }
        _ => None,
    }
}

fn command_exists(bin: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file())
}

fn select_current_asset(assets: &[ManifestAsset]) -> Option<&ManifestAsset> {
    let prefer_appimage = std::env::var_os("APPIMAGE").is_some();
    let has_dpkg = cfg!(target_os = "linux") && command_exists("dpkg");
    let has_rpm = cfg!(target_os = "linux") && command_exists("rpm");
    select_asset(
        assets,
        std::env::consts::OS,
        std::env::consts::ARCH,
        prefer_appimage,
        has_dpkg,
        has_rpm,
    )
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

fn default_config_dir() -> PathBuf {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library").join("Application Support"))
            .unwrap_or_else(std::env::temp_dir)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(std::env::temp_dir)
    }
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

fn load_prefs(path: &Path) -> PersistedPrefs {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_prefs(path: &Path, prefs: &PersistedPrefs) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create config dir: {e}"))?;
    }
    let text = serde_json::to_string_pretty(prefs).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text.as_bytes()).map_err(|e| format!("cannot write prefs: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot save prefs: {e}"))
}

/// Removes cached versions `<= current_version` and stray top-level `.part` files,
/// while preserving non-empty `.part` files in newer version directories for `Range` resume.
pub fn cleanup_old_cache(cache_dir: &Path, current_version: &str) {
    let Some(current) = parse_version(current_version) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "part") {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(ver) = parse_version(&name)
            && ver <= current
        {
            let _ = std::fs::remove_dir_all(&path);
        } else if let Ok(files) = std::fs::read_dir(&path) {
            for f in files.flatten() {
                let fp = f.path();
                if fp.is_file()
                    && fp.extension().is_some_and(|e| e == "part")
                    && std::fs::metadata(&fp).is_ok_and(|m| m.len() == 0)
                {
                    let _ = std::fs::remove_file(&fp);
                }
            }
        }
    }
}

/// Atomically replaces `current_appimage` with `new_file`, keeping a `.AppImage.bak` backup
/// and automatically rolling back if replacing or relaunching fails.
#[allow(dead_code)]
pub fn replace_appimage_with_rollback(
    new_file: &Path,
    current_appimage: &Path,
    spawn_relaunch: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<PathBuf, String> {
    let backup = current_appimage.with_extension("AppImage.bak");
    let staged = current_appimage.with_extension("AppImage.new");
    std::fs::copy(new_file, &staged).map_err(|e| format!("cannot stage new AppImage: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&staged)
            .map_err(|e| e.to_string())?
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&staged, perms).map_err(|e| e.to_string())?;
    }

    if current_appimage.exists() {
        let _ = std::fs::remove_file(&backup);
        std::fs::rename(current_appimage, &backup)
            .map_err(|e| format!("cannot backup current AppImage: {e}"))?;
    }
    if let Err(e) = std::fs::rename(&staged, current_appimage) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, current_appimage);
        }
        let _ = std::fs::remove_file(&staged);
        return Err(format!("cannot replace AppImage: {e}"));
    }
    if let Err(e) = spawn_relaunch(current_appimage) {
        if backup.exists() {
            let _ = std::fs::remove_file(current_appimage);
            let _ = std::fs::rename(&backup, current_appimage);
        }
        return Err(format!("cannot restart AppImage (rolled back): {e}"));
    }
    Ok(backup)
}

#[cfg(any(windows, test))]
fn windows_system32_path(rel_parts: &[&str]) -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut path = root.join("System32");
    for part in rel_parts {
        path.push(part);
    }
    path
}

#[cfg(any(windows, test))]
fn encode_powershell_utf16le_base64(script: &str) -> String {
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

fn launch_installer(file_path: &Path, asset_name: &str, silent: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = asset_name;
        let lower = file_path.to_string_lossy().to_ascii_lowercase();
        let mut cmd = if lower.ends_with(".msi") {
            let msiexec = windows_system32_path(&["msiexec.exe"]);
            let mut c = Command::new(msiexec);
            c.arg("/i").arg(file_path);
            if silent {
                c.args(["/qn", "/norestart"]);
            }
            c.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            c
        } else if silent {
            let ps_exe = windows_system32_path(&["WindowsPowerShell", "v1.0", "powershell.exe"]);
            let encoded = encode_powershell_utf16le_base64(SILENT_NSIS_RELAUNCH_SCRIPT);
            let mut c = Command::new(ps_exe);
            c.args([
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
            .env("BRIDGE_PARENT_PID", std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    c.env("BRIDGE_INSTALL_DIR", dir);
                }
                c.env("BRIDGE_RELAUNCH_EXE", exe);
            }
            c
        } else {
            // Direct execution avoids `cmd /C` shell parsing / command injection.
            let mut c = Command::new(file_path);
            c.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            c
        };
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("cannot launch installer: {e}"))
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (asset_name, silent);
        Command::new("open")
            .arg("--")
            .arg(file_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("cannot open disk image: {e}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = silent;
        if asset_name.to_ascii_lowercase().ends_with(".appimage") {
            if let Ok(mut perms) = std::fs::metadata(file_path).map(|m| m.permissions()) {
                perms.set_mode(0o755);
                let _ = std::fs::set_permissions(file_path, perms);
            }
            if let Some(current_appimage) = std::env::var_os("APPIMAGE").map(PathBuf::from) {
                replace_appimage_with_rollback(file_path, &current_appimage, |path| {
                    Command::new(path)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                })?;
                return Ok(());
            }
            Command::new(file_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("cannot launch AppImage: {e}"))
        } else {
            let safe_target = if file_path.is_absolute() {
                file_path.to_path_buf()
            } else {
                Path::new(".").join(file_path)
            };
            Command::new("xdg-open")
                .arg(safe_target)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("cannot open package: {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    fn test_asset_name() -> &'static str {
        if cfg!(windows) {
            "Bridge_0.2.0_x64-setup.exe"
        } else if cfg!(target_os = "macos") {
            "Bridge_0.2.0_aarch64.dmg"
        } else {
            "Bridge_0.2.0_amd64.AppImage"
        }
    }

    fn sample_assets() -> Vec<ManifestAsset> {
        vec![
            ManifestAsset {
                name: "Bridge_0.2.0_x64-setup.exe".into(),
                url: "https://github.com/LitrumCoder/Bridge/releases/download/v0.2.0/Bridge_0.2.0_x64-setup.exe".into(),
                size: Some(10),
                sha256: "a".repeat(64),
            },
            ManifestAsset {
                name: "Bridge_0.2.0_x64_en-US.msi".into(),
                url: "https://github.com/LitrumCoder/Bridge/releases/download/v0.2.0/Bridge_0.2.0_x64_en-US.msi".into(),
                size: Some(10),
                sha256: "b".repeat(64),
            },
            ManifestAsset {
                name: "Bridge_0.2.0_aarch64.dmg".into(),
                url: "https://github.com/LitrumCoder/Bridge/releases/download/v0.2.0/Bridge_0.2.0_aarch64.dmg".into(),
                size: Some(10),
                sha256: "c".repeat(64),
            },
            ManifestAsset {
                name: "Bridge_0.2.0_amd64.AppImage".into(),
                url: "https://github.com/LitrumCoder/Bridge/releases/download/v0.2.0/Bridge_0.2.0_amd64.AppImage".into(),
                size: Some(10),
                sha256: "d".repeat(64),
            },
            ManifestAsset {
                name: "Bridge_0.2.0_amd64.deb".into(),
                url: "https://github.com/LitrumCoder/Bridge/releases/download/v0.2.0/Bridge_0.2.0_amd64.deb".into(),
                size: Some(10),
                sha256: "e".repeat(64),
            },
            ManifestAsset {
                name: "Bridge-0.2.0-1.x86_64.rpm".into(),
                url: "https://github.com/LitrumCoder/Bridge/releases/download/v0.2.0/Bridge-0.2.0-1.x86_64.rpm".into(),
                size: Some(10),
                sha256: "f".repeat(64),
            },
        ]
    }

    fn make_manifest_json(
        base: &str,
        version: &str,
        asset_name: &str,
        len: usize,
        hash: &str,
    ) -> String {
        serde_json::json!({
            "version": version,
            "tag": format!("v{version}"),
            "html_url": format!("{base}/release"),
            "notes": "Test release",
            "assets": [{
                "name": asset_name,
                "url": format!("{base}/asset"),
                "size": len,
                "sha256": hash,
            }]
        })
        .to_string()
    }

    fn parse_header(req: &str, name: &str) -> Option<String> {
        let lower = name.to_ascii_lowercase();
        req.lines().skip(1).find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.trim()
                .to_ascii_lowercase()
                .eq(&lower)
                .then(|| v.trim().to_owned())
        })
    }

    #[test]
    fn semver_comparison_and_tag_stripping() {
        assert!(parse_version("v0.2.0").unwrap() > parse_version("0.1.9").unwrap());
        assert!(parse_version("0.2.0").unwrap() > parse_version("0.2.0-beta.1").unwrap());
        assert!(parse_version("not-a-version").is_none());
    }

    #[test]
    fn asset_selection_across_platforms() {
        let assets = sample_assets();
        assert_eq!(
            select_asset(&assets, "windows", "x86_64", false, false, false)
                .unwrap()
                .name,
            "Bridge_0.2.0_x64-setup.exe"
        );
        assert_eq!(
            select_asset(&assets, "macos", "aarch64", false, false, false)
                .unwrap()
                .name,
            "Bridge_0.2.0_aarch64.dmg"
        );
        assert_eq!(
            select_asset(&assets, "linux", "x86_64", true, true, false)
                .unwrap()
                .name,
            "Bridge_0.2.0_amd64.AppImage"
        );
        assert_eq!(
            select_asset(&assets, "linux", "x86_64", false, true, false)
                .unwrap()
                .name,
            "Bridge_0.2.0_amd64.deb"
        );
        assert_eq!(
            select_asset(&assets, "linux", "x86_64", false, false, true)
                .unwrap()
                .name,
            "Bridge-0.2.0-1.x86_64.rpm"
        );
    }

    #[test]
    fn url_allowlist_blocks_http_and_foreign_hosts() {
        let ok = Url::parse(
            "https://github.com/LitrumCoder/Bridge/releases/latest/download/update.json",
        )
        .unwrap();
        assert!(is_allowed_download_url(&ok, false));
        let api = Url::parse("https://api.github.com/repos/LitrumCoder/Bridge/releases").unwrap();
        assert!(is_allowed_download_url(&api, false));
        let cdn = Url::parse("https://release-assets.githubusercontent.com/abc/file.exe").unwrap();
        assert!(is_allowed_download_url(&cdn, false));
        let http = Url::parse("http://github.com/a").unwrap();
        assert!(!is_allowed_download_url(&http, false));
        let evil = Url::parse("https://evil.example/file.exe").unwrap();
        assert!(!is_allowed_download_url(&evil, false));
        let local = Url::parse("http://127.0.0.1:8080/update.json").unwrap();
        assert!(!is_allowed_download_url(&local, false));
        assert!(is_allowed_download_url(&local, true));
        let with_userinfo = Url::parse("https://user:pass@github.com/file.exe").unwrap();
        assert!(!is_allowed_download_url(&with_userinfo, false));
        let non_standard_port = Url::parse("https://github.com:8443/file.exe").unwrap();
        assert!(!is_allowed_download_url(&non_standard_port, false));
        assert!(!is_safe_asset_name("../evil.exe"));
        assert!(!is_safe_asset_name("sub/file.exe"));
        assert!(is_safe_asset_name("Bridge_0.2.0_x64-setup.exe"));

        assert!(content_range_matches("bytes 10-99/100", 10, Some(100)));
        assert!(!content_range_matches("bytes 10-99/200", 10, Some(100)));
        assert!(!content_range_matches("bytes 0-99/100", 10, Some(100)));
        assert!(!content_range_matches("bytes 10-5/100", 10, Some(100)));
        let ps = windows_system32_path(&["WindowsPowerShell", "v1.0", "powershell.exe"]);
        assert!(ps.to_string_lossy().contains("System32"));
        assert!(SILENT_NSIS_RELAUNCH_SCRIPT.contains("/S /UPDATE"));
        assert!(SILENT_NSIS_RELAUNCH_SCRIPT.contains("SHChangeNotify"));
        assert!(!encode_powershell_utf16le_base64(SILENT_NSIS_RELAUNCH_SCRIPT).is_empty());
    }

    #[test]
    fn sha256_sums_parser_and_cleanup_preserves_resumable_part() {
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let sums = format!("{hash}  Bridge_0.2.0_x64-setup.exe\n");
        assert_eq!(
            parse_sha256_sums(&sums, "Bridge_0.2.0_x64-setup.exe").as_deref(),
            Some(hash)
        );
        assert!(parse_sha256_sums(&sums, "other.exe").is_none());

        let dir = std::env::temp_dir().join(format!("bridge-upd-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("0.1.0")).unwrap();
        std::fs::create_dir_all(dir.join("0.2.0")).unwrap();
        std::fs::write(dir.join("0.1.0").join("old.exe"), b"old").unwrap();
        std::fs::write(dir.join("0.2.0").join("new.exe.part"), b"partial-data").unwrap();
        std::fs::write(dir.join("0.2.0").join("empty.exe.part"), b"").unwrap();
        std::fs::write(dir.join("0.2.0").join("new.exe"), b"new").unwrap();
        cleanup_old_cache(&dir, "0.1.0");
        assert!(!dir.join("0.1.0").exists());
        assert!(
            dir.join("0.2.0").join("new.exe.part").exists(),
            "non-empty .part for newer version must be kept for Range resume"
        );
        assert!(!dir.join("0.2.0").join("empty.exe.part").exists());
        assert!(dir.join("0.2.0").join("new.exe").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn appimage_rollback_restores_backup_on_relaunch_failure() {
        let dir = std::env::temp_dir().join(format!("bridge-appimg-rb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let current = dir.join("Bridge.AppImage");
        let downloaded = dir.join("Bridge_new.AppImage");
        std::fs::write(&current, b"old-appimage-v1").unwrap();
        std::fs::write(&downloaded, b"new-appimage-v2").unwrap();

        let err = replace_appimage_with_rollback(&downloaded, &current, |_| {
            Err("exec format error".into())
        })
        .unwrap_err();
        assert!(err.contains("rolled back"), "{err}");
        assert_eq!(
            std::fs::read(&current).unwrap(),
            b"old-appimage-v1",
            "original AppImage must be restored on failure"
        );

        let backup = replace_appimage_with_rollback(&downloaded, &current, |_| Ok(())).unwrap();
        assert_eq!(std::fs::read(&current).unwrap(), b"new-appimage-v2");
        assert_eq!(std::fs::read(&backup).unwrap(), b"old-appimage-v1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn range_resume_206_and_200_and_416_fallbacks() {
        let base_dir =
            std::env::temp_dir().join(format!("bridge-upd-range-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base_dir);
        let payload = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-bridge-full-payload".to_vec();
        let good_hash = to_hex(&Sha256::digest(&payload));
        let asset_name = test_asset_name();

        // Mode 0 = 206 Partial Content, Mode 1 = ignore Range (200 OK), Mode 2 = 416 then 200 OK.
        for (mode, label) in [(0u8, "206"), (1u8, "200"), (2u8, "416")] {
            let dir = base_dir.join(label);
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base = format!("http://{addr}");
            let manifest =
                make_manifest_json(&base, "0.2.0", asset_name, payload.len(), &good_hash);
            let data = payload.clone();
            let saw_range = Arc::new(AtomicUsize::new(0));
            let saw_range_c = saw_range.clone();

            tokio::spawn(async move {
                loop {
                    let Ok((mut s, _)) = listener.accept().await else {
                        break;
                    };
                    let m = manifest.clone();
                    let d = data.clone();
                    let sr = saw_range_c.clone();
                    tokio::spawn(async move {
                        let mut buf = [0u8; 4096];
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
                            return;
                        }
                        let range_hdr = parse_header(&req, "Range");
                        if let Some(r) = range_hdr {
                            sr.fetch_add(1, Ordering::SeqCst);
                            let offset: usize = r
                                .trim_start_matches("bytes=")
                                .trim_end_matches('-')
                                .parse()
                                .unwrap_or(0);
                            match mode {
                                0 => {
                                    let slice = &d[offset..];
                                    let head = format!(
                                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {offset}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                        d.len() - 1,
                                        d.len(),
                                        slice.len()
                                    );
                                    let _ = s.write_all(head.as_bytes()).await;
                                    let _ = s.write_all(slice).await;
                                    return;
                                }
                                2 => {
                                    let head = format!(
                                        "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                        d.len()
                                    );
                                    let _ = s.write_all(head.as_bytes()).await;
                                    return;
                                }
                                _ => {}
                            }
                        }
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            d.len()
                        );
                        let _ = s.write_all(head.as_bytes()).await;
                        let _ = s.write_all(&d).await;
                    });
                }
            });

            // Seed a partial `.part` file (first 10 bytes) before running updater.
            let part_dir = dir.join("cache").join("0.2.0");
            std::fs::create_dir_all(&part_dir).unwrap();
            std::fs::write(part_dir.join(format!("{asset_name}.part")), &payload[..10]).unwrap();

            let updater = Updater::with_paths(
                "0.1.0".into(),
                format!("{base}/update.json"),
                true,
                dir.join("updater.json"),
                dir.join("cache"),
            );
            let state = updater.check_and_download(None, false).await;
            assert!(
                matches!(state, UpdateState::Ready { ref version, .. } if version == "0.2.0"),
                "mode {label} failed: {state:?}"
            );
            assert!(
                saw_range.load(Ordering::SeqCst) >= 1,
                "mode {label} must send Range header"
            );
            assert_eq!(std::fs::read(part_dir.join(asset_name)).unwrap(), payload);
        }

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[tokio::test]
    async fn etag_304_skip_version_redirect_block_and_ed25519_sig() {
        let base_dir = std::env::temp_dir().join(format!("bridge-upd-adv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base_dir);
        let payload = b"bridge-signed-installer-payload".to_vec();
        let good_hash = to_hex(&Sha256::digest(&payload));
        let asset_name = test_asset_name();

        // Generate an ephemeral Ed25519 keypair via `ring`.
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pubkey: [u8; 32] = keypair.public_key().as_ref().try_into().unwrap();

        // 1. ETag 304 + Ed25519 valid signature + skip_version.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let manifest = make_manifest_json(&base, "0.2.0", asset_name, payload.len(), &good_hash);
        let valid_sig = to_hex(keypair.sign(manifest.as_bytes()).as_ref());
        let data = payload.clone();
        let not_modified_count = Arc::new(AtomicUsize::new(0));
        let asset_hits = Arc::new(AtomicUsize::new(0));
        let nm_c = not_modified_count.clone();
        let ah_c = asset_hits.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    break;
                };
                let m = manifest.clone();
                let sig = valid_sig.clone();
                let d = data.clone();
                let nm = nm_c.clone();
                let ah = ah_c.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");
                    if first.contains("/update.json.sig") {
                        let body = format!("{sig}\n");
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = s.write_all(head.as_bytes()).await;
                        let _ = s.write_all(body.as_bytes()).await;
                    } else if first.contains("/update.json") {
                        if parse_header(&req, "If-None-Match").as_deref() == Some("\"etag-v020\"") {
                            nm.fetch_add(1, Ordering::SeqCst);
                            let head = "HTTP/1.1 304 Not Modified\r\nETag: \"etag-v020\"\r\nConnection: close\r\n\r\n";
                            let _ = s.write_all(head.as_bytes()).await;
                        } else {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: \"etag-v020\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                m.len()
                            );
                            let _ = s.write_all(head.as_bytes()).await;
                            let _ = s.write_all(m.as_bytes()).await;
                        }
                    } else if first.contains("/evil-redirect") {
                        let head = "HTTP/1.1 302 Found\r\nLocation: https://evil.example/payload.exe\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = s.write_all(head.as_bytes()).await;
                    } else {
                        ah.fetch_add(1, Ordering::SeqCst);
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            d.len()
                        );
                        let _ = s.write_all(head.as_bytes()).await;
                        let _ = s.write_all(&d).await;
                    }
                });
            }
        });

        let d1 = base_dir.join("signed");
        let updater = Updater::with_paths(
            "0.1.0".into(),
            format!("{base}/update.json"),
            true,
            d1.join("updater.json"),
            d1.join("cache"),
        )
        .with_public_key(pubkey);

        // Skip version prevents download.
        updater.set_skip_version(Some("0.2.0".into())).unwrap();
        let skipped = updater.check_and_download(None, false).await;
        assert!(matches!(skipped, UpdateState::UpToDate { .. }));
        assert_eq!(asset_hits.load(Ordering::SeqCst), 0);

        // Second check sends If-None-Match and receives 304 Not Modified.
        let cached_304 = updater.check_and_download(None, false).await;
        assert!(matches!(cached_304, UpdateState::UpToDate { .. }));
        assert_eq!(not_modified_count.load(Ordering::SeqCst), 1);

        // Clear skip + reset channel ETag -> downloads and verifies valid Ed25519 signature.
        updater.set_skip_version(None).unwrap();
        updater.set_channel(UpdateChannel::Beta).unwrap();
        updater.set_channel(UpdateChannel::Stable).unwrap();
        let ready = updater.check_and_download(None, false).await;
        assert!(matches!(ready, UpdateState::Ready { version, .. } if version == "0.2.0"));
        assert_eq!(asset_hits.load(Ordering::SeqCst), 1);

        // 2. Wrong Ed25519 public key rejects manifest!
        let d2 = base_dir.join("badsig");
        let bad_updater = Updater::with_paths(
            "0.1.0".into(),
            format!("{base}/update.json"),
            true,
            d2.join("updater.json"),
            d2.join("cache"),
        )
        .with_public_key([0x99; 32]);
        let bad_sig_state = bad_updater.check_and_download(None, false).await;
        assert!(
            matches!(bad_sig_state, UpdateState::Error { ref message } if message.contains("Ed25519")),
            "unexpected state: {bad_sig_state:?}"
        );

        // 3. Redirect to disallowed foreign host is blocked!
        let d3 = base_dir.join("redir");
        let redir_updater = Updater::with_paths(
            "0.1.0".into(),
            format!("{base}/evil-redirect"),
            true,
            d3.join("updater.json"),
            d3.join("cache"),
        );
        let redir_state = redir_updater.check_and_download(None, false).await;
        assert!(
            matches!(redir_state, UpdateState::Error { .. }),
            "disallowed redirect must fail: {redir_state:?}"
        );

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[tokio::test]
    async fn local_http_end_to_end_download_cache_and_bad_hash_rejection() {
        let base_dir = std::env::temp_dir().join(format!("bridge-upd-http-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base_dir);
        let payload = b"bridge-installer-bytes".to_vec();
        let good_hash = to_hex(&Sha256::digest(&payload));
        let asset_name = test_asset_name();

        // 1. Valid download + cache reuse.
        let (base, hits) = {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base = format!("http://{addr}");
            let manifest =
                make_manifest_json(&base, "0.2.0", asset_name, payload.len(), &good_hash);
            let data = payload.clone();
            let hits = Arc::new(Mutex::new(0usize));
            let hits_c = hits.clone();
            tokio::spawn(async move {
                loop {
                    let Ok((mut s, _)) = listener.accept().await else {
                        break;
                    };
                    let m = manifest.clone();
                    let d = data.clone();
                    let hc = hits_c.clone();
                    tokio::spawn(async move {
                        let mut buf = [0u8; 2048];
                        let n = s.read(&mut buf).await.unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let first = req.lines().next().unwrap_or("");
                        let (ct, body) = if first.contains("/update.json") {
                            ("application/json", m.into_bytes())
                        } else {
                            *hc.lock().unwrap() += 1;
                            ("application/octet-stream", d)
                        };
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = s.write_all(head.as_bytes()).await;
                        let _ = s.write_all(&body).await;
                    });
                }
            });
            (base, hits)
        };

        let updater = Updater::with_paths(
            "0.1.0".into(),
            format!("{base}/update.json"),
            true,
            base_dir.join("updater.json"),
            base_dir.join("cache"),
        );
        assert!(matches!(
            updater.check_and_download(None, false).await,
            UpdateState::Ready { version, .. } if version == "0.2.0"
        ));
        assert_eq!(*hits.lock().unwrap(), 1);
        assert!(matches!(
            updater.check_and_download(None, false).await,
            UpdateState::Ready { version, .. } if version == "0.2.0"
        ));
        assert_eq!(*hits.lock().unwrap(), 1, "cached update must be reused");

        // 2. Corrupted payload rejected and .part removed.
        let bad_dir = base_dir.join("bad");
        let bad_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let bad_addr = bad_listener.local_addr().unwrap();
        let bad_base = format!("http://{bad_addr}");
        let bad_manifest = make_manifest_json(
            &bad_base,
            "0.2.0",
            asset_name,
            payload.len(),
            &"0".repeat(64),
        );
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = bad_listener.accept().await else {
                    break;
                };
                let m = bad_manifest.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");
                    let (ct, body) = if first.contains("/update.json") {
                        ("application/json", m.into_bytes())
                    } else {
                        ("application/octet-stream", b"corrupt".to_vec())
                    };
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&body).await;
                });
            }
        });
        let bad_updater = Updater::with_paths(
            "0.1.0".into(),
            format!("{bad_base}/update.json"),
            true,
            bad_dir.join("updater.json"),
            bad_dir.join("cache"),
        );
        let state = bad_updater.check_and_download(None, false).await;
        assert!(matches!(state, UpdateState::Error { message } if message.contains("SHA-256")));
        assert!(
            !bad_dir
                .join("cache")
                .join("0.2.0")
                .join(asset_name)
                .exists()
        );
        assert!(
            !bad_dir
                .join("cache")
                .join("0.2.0")
                .join(format!("{asset_name}.part"))
                .exists()
        );
        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[tokio::test]
    async fn beta_channel_resolves_prerelease_while_stable_ignores_it() {
        let base_dir = std::env::temp_dir().join(format!("bridge-upd-beta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base_dir);
        let payload = b"beta-prerelease-installer".to_vec();
        let hash = to_hex(&Sha256::digest(&payload));
        let asset_name = test_asset_name();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let beta_manifest =
            make_manifest_json(&base, "0.2.0-beta.1", asset_name, payload.len(), &hash);
        let releases_json = serde_json::json!([
            {
                "tag_name": "v0.2.0-beta.1",
                "draft": false,
                "prerelease": true,
                "assets": [{
                    "name": "update.json",
                    "browser_download_url": format!("{base}/beta-update.json")
                }]
            }
        ])
        .to_string();
        let data = payload.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    break;
                };
                let rel = releases_json.clone();
                let bm = beta_manifest.clone();
                let d = data.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first = req.lines().next().unwrap_or("");
                    let (ct, body) = if first.contains("/releases") {
                        ("application/json", rel.into_bytes())
                    } else if first.contains("/beta-update.json") {
                        ("application/json", bm.into_bytes())
                    } else {
                        ("application/octet-stream", d)
                    };
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&body).await;
                });
            }
        });

        let updater = Updater::with_paths(
            "0.1.0".into(),
            format!("{base}/beta-update.json"),
            true,
            base_dir.join("updater.json"),
            base_dir.join("cache"),
        )
        .with_beta_url(format!("{base}/releases?per_page=10"));

        // Stable channel ignores prereleases.
        let stable_state = updater.check_and_download(None, false).await;
        assert!(matches!(stable_state, UpdateState::UpToDate { .. }));

        // Beta channel resolves prerelease via releases list and downloads it.
        updater.set_channel(UpdateChannel::Beta).unwrap();
        let beta_state = updater.check_and_download(None, false).await;
        assert!(
            matches!(beta_state, UpdateState::Ready { ref version, .. } if version == "0.2.0-beta.1"),
            "unexpected beta state: {beta_state:?}"
        );

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[tokio::test]
    async fn range_206_without_content_range_or_mismatched_total_restarts_cleanly() {
        let base_dir =
            std::env::temp_dir().join(format!("bridge-upd-cr-sec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base_dir);
        let payload = b"0123456789abcdefghijklmnopqrstuvwxyz-secure-resume".to_vec();
        let good_hash = to_hex(&Sha256::digest(&payload));
        let asset_name = test_asset_name();

        // Mode 0: 206 missing Content-Range header; Mode 1: 206 with mismatched total size.
        for (mode, label) in [(0u8, "missing_cr"), (1u8, "wrong_total")] {
            let dir = base_dir.join(label);
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base = format!("http://{addr}");
            let manifest =
                make_manifest_json(&base, "0.2.0", asset_name, payload.len(), &good_hash);
            let data = payload.clone();
            let asset_hits = Arc::new(AtomicUsize::new(0));
            let ah_c = asset_hits.clone();

            tokio::spawn(async move {
                loop {
                    let Ok((mut s, _)) = listener.accept().await else {
                        break;
                    };
                    let m = manifest.clone();
                    let d = data.clone();
                    let ah = ah_c.clone();
                    tokio::spawn(async move {
                        let mut buf = [0u8; 4096];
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
                            return;
                        }
                        ah.fetch_add(1, Ordering::SeqCst);
                        if parse_header(&req, "Range").is_some() {
                            if mode == 0 {
                                // Broken proxy returns 206 with NO Content-Range!
                                let head = format!(
                                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    d.len()
                                );
                                let _ = s.write_all(head.as_bytes()).await;
                                let _ = s.write_all(&d).await;
                            } else {
                                // Server serves different version length in Content-Range!
                                let head = format!(
                                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 10-{}/{}\r\nContent-Length: 5\r\nConnection: close\r\n\r\n12345",
                                    d.len() + 99,
                                    d.len() + 100
                                );
                                let _ = s.write_all(head.as_bytes()).await;
                            }
                            return;
                        }
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            d.len()
                        );
                        let _ = s.write_all(head.as_bytes()).await;
                        let _ = s.write_all(&d).await;
                    });
                }
            });

            let part_dir = dir.join("cache").join("0.2.0");
            std::fs::create_dir_all(&part_dir).unwrap();
            std::fs::write(part_dir.join(format!("{asset_name}.part")), &payload[..10]).unwrap();

            let updater = Updater::with_paths(
                "0.1.0".into(),
                format!("{base}/update.json"),
                true,
                dir.join("updater.json"),
                dir.join("cache"),
            );
            let state = updater.check_and_download(None, false).await;
            assert!(
                matches!(state, UpdateState::Ready { ref version, .. } if version == "0.2.0"),
                "mode {label} must restart cleanly and verify SHA-256: {state:?}"
            );
            assert_eq!(
                asset_hits.load(Ordering::SeqCst),
                2,
                "must fallback to fresh GET"
            );
            assert_eq!(std::fs::read(part_dir.join(asset_name)).unwrap(), payload);
        }

        let _ = std::fs::remove_dir_all(&base_dir);
    }
}
