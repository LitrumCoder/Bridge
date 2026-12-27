//! Persistent offline license and 14-day Pro trial store (`data_dir/license.toml`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use bridge_ipc::LicenseStatusDto;
use bridge_license::{
    ED25519_PUBKEY_LEN, LicenseError, LicenseState, evaluate_state_with_public_key, pubkey,
    verify_with_public_key,
};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::trust::unix_now;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct LicenseFile {
    #[serde(default)]
    trial_started_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    license_key: Option<String>,
}

/// Thread-safe license and trial store backed atomically by `license.toml`.
pub struct LicenseStore {
    state: Mutex<LicenseFile>,
    path: Option<PathBuf>,
    public_key: [u8; ED25519_PUBKEY_LEN],
}

impl LicenseStore {
    /// Creates an in-memory store starting a fresh 14-day Pro trial right now (tests / default).
    pub fn in_memory() -> Arc<Self> {
        Self::in_memory_with(unix_now(), None, *pubkey::public_key())
    }

    /// Creates an in-memory store with explicit trial timestamp, optional key, and public key.
    pub fn in_memory_with(
        trial_started_at: u64,
        license_key: Option<String>,
        public_key: [u8; ED25519_PUBKEY_LEN],
    ) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(LicenseFile {
                trial_started_at,
                license_key,
            }),
            path: None,
            public_key,
        })
    }

    /// Opens `path` (`data_dir/license.toml`), initializing and persisting the 14-day trial on first launch.
    pub fn open(path: &Path) -> std::io::Result<Arc<Self>> {
        Self::open_with_public_key(path, *pubkey::public_key())
    }

    /// Opens `path` using a custom Ed25519 verifying key (for deterministic tests).
    pub fn open_with_public_key(
        path: &Path,
        public_key: [u8; ED25519_PUBKEY_LEN],
    ) -> std::io::Result<Arc<Self>> {
        let mut needs_save = false;
        let mut file = match std::fs::read_to_string(path) {
            Ok(text) => match toml::from_str::<LicenseFile>(&text) {
                Ok(parsed) => parsed,
                Err(e) => {
                    warn!(path = %path.display(), "corrupted license.toml ({e}); reinitializing trial");
                    needs_save = true;
                    LicenseFile {
                        trial_started_at: unix_now(),
                        license_key: None,
                    }
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                needs_save = true;
                LicenseFile {
                    trial_started_at: unix_now(),
                    license_key: None,
                }
            }
            Err(e) => return Err(e),
        };

        if file.trial_started_at == 0 {
            file.trial_started_at = unix_now();
            needs_save = true;
        }

        let store = Arc::new(Self {
            state: Mutex::new(file),
            path: Some(path.to_path_buf()),
            public_key,
        });
        if needs_save {
            store.save_strict()?;
        }
        Ok(store)
    }

    fn lock(&self) -> MutexGuard<'_, LicenseFile> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Evaluates the current offline license state at wall-clock time `now`.
    pub fn state(&self) -> LicenseState {
        self.state_at(unix_now())
    }

    /// Evaluates the offline license state at an explicit Unix timestamp.
    pub fn state_at(&self, now_unix: u64) -> LicenseState {
        let guard = self.lock();
        evaluate_state_with_public_key(
            guard.trial_started_at,
            guard.license_key.as_deref(),
            &self.public_key,
            now_unix,
        )
    }

    /// Returns the IPC/FFI-friendly status snapshot at wall-clock time `now`.
    pub fn status(&self) -> LicenseStatusDto {
        self.status_at(unix_now())
    }

    /// Returns the IPC/FFI-friendly status snapshot at an explicit Unix timestamp.
    pub fn status_at(&self, now_unix: u64) -> LicenseStatusDto {
        status_dto(&self.state_at(now_unix))
    }

    /// Verifies and activates a `BRIDGE-PRO-...` license key, persisting it atomically.
    pub fn activate(&self, key: &str) -> Result<LicenseStatusDto, LicenseError> {
        self.activate_at(key, unix_now())
    }

    /// Verifies and activates a license key against an explicit Unix timestamp.
    pub fn activate_at(&self, key: &str, now_unix: u64) -> Result<LicenseStatusDto, LicenseError> {
        let trimmed = key.trim();
        let _payload = verify_with_public_key(trimmed, &self.public_key, now_unix)?;
        let snapshot = {
            let mut guard = self.lock();
            guard.license_key = Some(trimmed.to_owned());
            guard.clone()
        };
        self.save_snapshot(&snapshot);
        Ok(self.status_at(now_unix))
    }

    /// Clears any installed license key without resetting the original `trial_started_at` timestamp.
    pub fn clear(&self) -> LicenseStatusDto {
        self.clear_at(unix_now())
    }

    /// Clears any installed license key and returns the resulting status at `now_unix`.
    pub fn clear_at(&self, now_unix: u64) -> LicenseStatusDto {
        let snapshot = {
            let mut guard = self.lock();
            guard.license_key = None;
            guard.clone()
        };
        self.save_snapshot(&snapshot);
        self.status_at(now_unix)
    }

    /// Returns `true` if `connected_peers` simultaneous devices are permitted under the active tier.
    pub fn allows_peer_count(&self, connected_peers: usize) -> bool {
        self.state().allows_peer_count(connected_peers)
    }

    /// Returns `true` if Fleet Control features are unlocked under the active tier.
    pub fn allows_fleet_control(&self) -> bool {
        self.state().allows_fleet_control()
    }

    fn save_strict(&self) -> std::io::Result<()> {
        let snapshot = self.lock().clone();
        let Some(path) = &self.path else {
            return Ok(());
        };
        let text =
            toml::to_string_pretty(&snapshot).map_err(|e| std::io::Error::other(e.to_string()))?;
        write_atomic(path, text.as_bytes())
    }

    fn save_snapshot(&self, snapshot: &LicenseFile) {
        let Some(path) = &self.path else { return };
        let result = toml::to_string_pretty(snapshot)
            .map_err(|e| std::io::Error::other(e.to_string()))
            .and_then(|text| write_atomic(path, text.as_bytes()));
        if let Err(e) = result {
            warn!(path = %path.display(), "cannot save license.toml: {e}");
        }
    }
}

/// Converts a [`LicenseState`] into its wire-level [`LicenseStatusDto`].
pub fn status_dto(state: &LicenseState) -> LicenseStatusDto {
    let ent = state.entitlements();
    LicenseStatusDto {
        tier: state.tier().as_str().to_owned(),
        active: state.is_active(),
        holder: state.holder().map(str::to_owned),
        license_id: state.license_id().map(str::to_owned),
        expires_at: state.expires_at(),
        trial_days_left: state.trial_days_left(),
        max_devices: ent.max_connected_peers,
        fleet_control_enabled: ent.fleet_control_enabled,
        advanced_midi_enabled: ent.advanced_midi_enabled,
        expired: state.expired_license(),
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("license.toml");
    let tmp = path.with_file_name(format!("{file_name}.tmp.{}", std::process::id()));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use bridge_license::{
        LicensePayload, LicensePlan, SCHEMA_VERSION, TRIAL_DURATION_SECS, public_key_from_pkcs8,
        sign_payload_pkcs8,
    };
    use ring::rand::SystemRandom;
    use ring::signature::Ed25519KeyPair;

    use super::*;

    fn test_keypair() -> (Vec<u8>, [u8; 32]) {
        let rng = SystemRandom::new();
        let doc = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let der = doc.as_ref().to_vec();
        let pk = public_key_from_pkcs8(&der).unwrap();
        (der, pk)
    }

    #[test]
    fn first_launch_persists_trial_and_activates_and_clears() {
        let dir = std::env::temp_dir().join(format!("bridge-license-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("license.toml");
        let (pkcs8, pubkey) = test_keypair();

        let store = LicenseStore::open_with_public_key(&path, pubkey).unwrap();
        assert!(
            path.exists(),
            "license.toml should be created on first launch"
        );
        let initial = store.status();
        assert_eq!(initial.tier, "trial");
        assert!(initial.active);
        assert_eq!(initial.trial_days_left, 14);
        assert!(store.allows_peer_count(5));
        assert!(store.allows_fleet_control());

        // Reject invalid key without mutating state
        assert!(store.activate("BRIDGE-PRO-invalid.key").is_err());
        assert_eq!(store.status().tier, "trial");

        // Activate a valid Pro lifetime key
        let now = unix_now();
        let payload = LicensePayload {
            v: SCHEMA_VERSION,
            plan: LicensePlan::Pro,
            holder: "Studio Owner".into(),
            license_id: "lic_store_001".into(),
            issued_at: now.saturating_sub(10),
            expires_at: None,
            max_devices: 0,
        };
        let token = sign_payload_pkcs8(&payload, &pkcs8).unwrap();
        let activated = store.activate(&token).unwrap();
        assert_eq!(activated.tier, "pro");
        assert!(activated.active);
        assert_eq!(activated.holder.as_deref(), Some("Studio Owner"));
        assert_eq!(activated.license_id.as_deref(), Some("lic_store_001"));
        assert_eq!(activated.max_devices, 0);
        assert!(activated.fleet_control_enabled);
        assert!(activated.advanced_midi_enabled);
        assert!(!activated.expired);

        // Reload from disk and confirm persistence
        let reloaded = LicenseStore::open_with_public_key(&path, pubkey).unwrap();
        let st = reloaded.status();
        assert_eq!(st.tier, "pro");
        assert_eq!(st.license_id.as_deref(), Some("lic_store_001"));

        // Clear key -> reverts to trial (or Free after 14 days), without resetting trial_started_at
        let cleared = reloaded.clear();
        assert_eq!(cleared.tier, "trial");
        let after_trial = reloaded.status_at(now + TRIAL_DURATION_SECS + 60);
        assert_eq!(after_trial.tier, "free");
        assert!(!after_trial.active);
        assert_eq!(after_trial.max_devices, 2);
        assert!(!after_trial.fleet_control_enabled);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
