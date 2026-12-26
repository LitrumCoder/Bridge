//! Background GitHub Releases auto-updater using static `update.json` (no API rate limits),
//! strict HTTPS host allowlist, and mandatory SHA-256 verification before launching installers.

use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::Url;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/LitrumCoder/Bridge/releases/latest/download/update.json";
pub const UPDATE_EVENT: &str = "update-status";

const ALLOWED_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_REDIRECTS: usize = 8;
const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
const PROGRESS_THROTTLE: Duration = Duration::from_millis(200);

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

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedPrefs {
    #[serde(default = "default_true")]
    auto_update: bool,
}

fn default_true() -> bool {
    true
}

struct Inner {
    state: UpdateState,
    auto_update: bool,
    in_progress: bool,
}

#[derive(Clone)]
pub struct Updater {
    inner: Arc<Mutex<Inner>>,
    current_version: String,
    manifest_url: String,
    allow_loopback: bool,
    config_path: PathBuf,
    cache_dir: PathBuf,
}

impl Updater {
    pub fn new() -> Self {
        let current_version = env!("CARGO_PKG_VERSION").to_owned();
        let override_url = std::env::var("BRIDGE_UPDATE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let allow_loopback = override_url
            .as_deref()
            .and_then(|u| Url::parse(u).ok())
            .is_some_and(|u| is_loopback_host(u.host_str()));
        let manifest_url = override_url.unwrap_or_else(|| DEFAULT_MANIFEST_URL.to_owned());
        let config_path = default_config_dir().join("bridge").join("updater.json");
        let cache_dir = default_cache_dir().join("bridge").join("updates");
        Self::with_paths(
            current_version,
            manifest_url,
            allow_loopback,
            config_path,
            cache_dir,
        )
    }

    pub fn with_paths(
        current_version: String,
        manifest_url: String,
        allow_loopback: bool,
        config_path: PathBuf,
        cache_dir: PathBuf,
    ) -> Self {
        let auto_update = load_prefs(&config_path).auto_update;
        cleanup_old_cache(&cache_dir, &current_version);
        Self {
            inner: Arc::new(Mutex::new(Inner {
                state: UpdateState::Idle,
                auto_update,
                in_progress: false,
            })),
            current_version,
            manifest_url,
            allow_loopback,
            config_path,
            cache_dir,
        }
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
            .auto_update
    }

    pub fn set_auto_update(&self, enabled: bool) -> Result<(), String> {
        {
            let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            inner.auto_update = enabled;
        }
        save_prefs(
            &self.config_path,
            &PersistedPrefs {
                auto_update: enabled,
            },
        )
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

    pub async fn check_and_download(
        &self,
        app: Option<&AppHandle>,
        silent_errors: bool,
    ) -> UpdateState {
        if !self.try_begin() {
            return self.status();
        }
        let result = self.run_check_and_download(app).await;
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

    async fn run_check_and_download(&self, app: Option<&AppHandle>) -> Result<UpdateState, String> {
        self.set_state(app, UpdateState::Checking);
        install_rustls_provider();
        let client = build_client(self.allow_loopback)?;

        let manifest_url = Url::parse(&self.manifest_url)
            .map_err(|e| format!("invalid update manifest URL: {e}"))?;
        if !is_allowed_download_url(&manifest_url, self.allow_loopback) {
            return Err("update manifest URL host is not allowed".into());
        }

        let resp = client
            .get(manifest_url)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| format!("cannot fetch update manifest: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("update manifest returned HTTP {}", resp.status()));
        }
        let body = resp
            .bytes()
            .await
            .map_err(|e| format!("cannot read update manifest: {e}"))?;
        if body.len() > MAX_MANIFEST_BYTES {
            return Err("update manifest is too large".into());
        }
        let manifest: UpdateManifest = serde_json::from_slice(&body)
            .map_err(|e| format!("invalid update manifest JSON: {e}"))?;

        let current = parse_version(&self.current_version)
            .ok_or_else(|| format!("invalid current version: {}", self.current_version))?;
        let candidate = parse_version(&manifest.version)
            .ok_or_else(|| format!("invalid remote version: {}", manifest.version))?;
        if candidate <= current {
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
        let _ = std::fs::remove_file(&part_path);
        let download = client
            .get(asset_url)
            .send()
            .await
            .map_err(|e| format!("cannot download update: {e}"))?;
        if !download.status().is_success() {
            return Err(format!(
                "update download returned HTTP {}",
                download.status()
            ));
        }
        let total = asset.size.or_else(|| download.content_length());
        self.set_state(
            app,
            UpdateState::Downloading {
                version: candidate.to_string(),
                asset: asset.name.clone(),
                downloaded: 0,
                total,
                notes: manifest.notes.clone(),
                html_url: manifest.html_url.clone(),
            },
        );

        let mut file = tokio::fs::File::create(&part_path)
            .await
            .map_err(|e| format!("cannot create temp update file: {e}"))?;
        let mut hasher = Sha256::new();
        let mut downloaded = 0u64;
        let mut last_emit = Instant::now();
        let mut stream = download.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = match chunk {
                Ok(b) => b,
                Err(e) => {
                    let _ = tokio::fs::remove_file(&part_path).await;
                    return Err(format!("update stream interrupted: {e}"));
                }
            };
            hasher.update(&bytes);
            if let Err(e) = file.write_all(&bytes).await {
                let _ = tokio::fs::remove_file(&part_path).await;
                return Err(format!("cannot write update file: {e}"));
            }
            downloaded += bytes.len() as u64;
            if last_emit.elapsed() >= PROGRESS_THROTTLE {
                last_emit = Instant::now();
                self.set_state(
                    app,
                    UpdateState::Downloading {
                        version: candidate.to_string(),
                        asset: asset.name.clone(),
                        downloaded,
                        total,
                        notes: manifest.notes.clone(),
                        html_url: manifest.html_url.clone(),
                    },
                );
            }
        }
        if let Err(e) = file.flush().await {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(format!("cannot flush update file: {e}"));
        }
        drop(file);

        let actual_sha = to_hex(&hasher.finalize());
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

    pub fn install(&self) -> Result<(), String> {
        let (file_path, asset, expected_sha) = match self.status() {
            UpdateState::Ready {
                file_path,
                asset,
                sha256,
                ..
            } => (PathBuf::from(file_path), asset, sha256),
            _ => return Err("no downloaded update is ready to install".into()),
        };
        if !file_path.is_file() {
            return Err("downloaded update file is missing".into());
        }
        let actual_sha = file_sha256_hex(&file_path)?;
        if actual_sha != expected_sha {
            return Err("cached update failed SHA-256 check before launch".into());
        }
        launch_installer(&file_path, &asset)
    }
}

impl Default for Updater {
    fn default() -> Self {
        Self::new()
    }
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
    let Some(host) = url.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    if allow_loopback && url.scheme() == "http" && is_loopback_host(Some(lower.as_str())) {
        return true;
    }
    url.scheme() == "https" && ALLOWED_HOSTS.contains(&lower.as_str())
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
                if fp.is_file() && fp.extension().is_some_and(|e| e == "part") {
                    let _ = std::fs::remove_file(&fp);
                }
            }
        }
    }
}

fn launch_installer(file_path: &Path, asset_name: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = asset_name;
        let lower = file_path.to_string_lossy().to_ascii_lowercase();
        let mut cmd = if lower.ends_with(".msi") {
            let mut c = Command::new("msiexec");
            c.arg("/i").arg(file_path);
            c
        } else {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let mut c = Command::new("cmd");
            c.args(["/C", "start", ""])
                .arg(file_path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            c
        };
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("cannot launch installer: {e}"))
    }
    #[cfg(target_os = "macos")]
    {
        let _ = asset_name;
        Command::new("open")
            .arg(file_path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("cannot open disk image: {e}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::fs::PermissionsExt;
        if asset_name.to_ascii_lowercase().ends_with(".appimage") {
            if let Ok(mut perms) = std::fs::metadata(file_path).map(|m| m.permissions()) {
                perms.set_mode(0o755);
                let _ = std::fs::set_permissions(file_path, perms);
            }
            if let Some(current_appimage) = std::env::var_os("APPIMAGE").map(PathBuf::from) {
                let backup = current_appimage.with_extension("AppImage.bak");
                let staged = current_appimage.with_extension("AppImage.new");
                std::fs::copy(file_path, &staged)
                    .map_err(|e| format!("cannot stage new AppImage: {e}"))?;
                let mut perms = std::fs::metadata(&staged)
                    .map_err(|e| e.to_string())?
                    .permissions();
                perms.set_mode(0o755);
                std::fs::set_permissions(&staged, perms).map_err(|e| e.to_string())?;
                if current_appimage.exists() {
                    let _ = std::fs::remove_file(&backup);
                    std::fs::rename(&current_appimage, &backup)
                        .map_err(|e| format!("cannot backup current AppImage: {e}"))?;
                }
                if let Err(e) = std::fs::rename(&staged, &current_appimage) {
                    if backup.exists() {
                        let _ = std::fs::rename(&backup, &current_appimage);
                    }
                    let _ = std::fs::remove_file(&staged);
                    return Err(format!("cannot replace AppImage: {e}"));
                }
                if let Err(e) = Command::new(&current_appimage).spawn() {
                    if backup.exists() {
                        let _ = std::fs::rename(&backup, &current_appimage);
                    }
                    return Err(format!("cannot restart AppImage: {e}"));
                }
                return Ok(());
            }
            Command::new(file_path)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("cannot launch AppImage: {e}"))
        } else {
            Command::new("xdg-open")
                .arg(file_path)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("cannot open package: {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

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
        let cdn = Url::parse("https://release-assets.githubusercontent.com/abc/file.exe").unwrap();
        assert!(is_allowed_download_url(&cdn, false));
        let http = Url::parse("http://github.com/a").unwrap();
        assert!(!is_allowed_download_url(&http, false));
        let evil = Url::parse("https://evil.example/file.exe").unwrap();
        assert!(!is_allowed_download_url(&evil, false));
        let local = Url::parse("http://127.0.0.1:8080/update.json").unwrap();
        assert!(!is_allowed_download_url(&local, false));
        assert!(is_allowed_download_url(&local, true));
        assert!(!is_safe_asset_name("../evil.exe"));
        assert!(!is_safe_asset_name("sub/file.exe"));
        assert!(is_safe_asset_name("Bridge_0.2.0_x64-setup.exe"));
    }

    #[test]
    fn sha256_sums_parser_and_cleanup() {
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
        std::fs::write(dir.join("0.2.0").join("new.exe.part"), b"part").unwrap();
        std::fs::write(dir.join("0.2.0").join("new.exe"), b"new").unwrap();
        cleanup_old_cache(&dir, "0.1.0");
        assert!(!dir.join("0.1.0").exists());
        assert!(!dir.join("0.2.0").join("new.exe.part").exists());
        assert!(dir.join("0.2.0").join("new.exe").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn local_http_end_to_end_download_cache_and_bad_hash_rejection() {
        let base_dir = std::env::temp_dir().join(format!("bridge-upd-http-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base_dir);
        let payload = b"bridge-installer-bytes".to_vec();
        let good_hash = to_hex(&Sha256::digest(&payload));
        let asset_name = if cfg!(windows) {
            "Bridge_0.2.0_x64-setup.exe"
        } else if cfg!(target_os = "macos") {
            "Bridge_0.2.0_aarch64.dmg"
        } else {
            "Bridge_0.2.0_amd64.AppImage"
        };

        let make_manifest = |base: &str, hash: &str| {
            serde_json::json!({
                "version": "0.2.0",
                "tag": "v0.2.0",
                "html_url": format!("{base}/release"),
                "notes": "Test release",
                "assets": [{
                    "name": asset_name,
                    "url": format!("{base}/asset"),
                    "size": payload.len(),
                    "sha256": hash,
                }]
            })
            .to_string()
        };

        // 1. Valid download + cache reuse.
        let (base, hits) = {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base = format!("http://{addr}");
            let manifest = make_manifest(&base, &good_hash);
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
        let bad_manifest = make_manifest(&bad_base, &"0".repeat(64));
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
}
