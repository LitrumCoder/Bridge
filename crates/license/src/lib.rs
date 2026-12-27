//! Offline Ed25519 license verification and fair tier gating for Bridge.
//!
//! # Token format
//!
//! ```text
//! BRIDGE-PRO-<base64url_nopad(json_payload)>.<base64url_nopad(ed25519_sig_64bytes)>
//! ```
//!
//! # Signature domain separation
//!
//! The 64-byte Ed25519 signature is computed over the exact ASCII byte sequence:
//!
//! ```text
//! b"bridge-license-v1:" || <base64url_nopad(json_payload)>
//! ```
//!
//! The signature is verified *before* decoding or parsing the JSON payload.
//!
//! # Device limits (`max_devices`)
//!
//! - `0` means **unlimited** simultaneous connected devices (default for `pro` and active 14-day `ProTrial`).
//! - `Free` allows up to `2` simultaneous connected devices (`FREE_MAX_DEVICES = 2`) with all core
//!   features (cursor/keyboard sharing, clipboard, file transfer, auto-updates) permanently unlocked.
//! - `Pro` allows `0` (unlimited) or `>= 3` simultaneous devices.
//! - `Team` allows `0` (unlimited) or `>= 10` simultaneous devices.

pub mod base64url;
pub mod pubkey;

use std::fmt;
use std::str::FromStr;

use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Prefix of every Bridge offline license key.
pub const LICENSE_PREFIX: &str = "BRIDGE-PRO-";
/// Domain-separation prefix prepended to the base64url payload bytes prior to Ed25519 signing.
pub const SIGNING_DOMAIN: &[u8] = b"bridge-license-v1:";
/// Supported payload schema version.
pub const SCHEMA_VERSION: u8 = 1;
/// Hard upper bound on a license token string (bytes) to avoid oversized untrusted inputs.
pub const MAX_TOKEN_LEN: usize = 4096;
/// Maximum UTF-8 byte length of `LicensePayload::holder`.
pub const MAX_HOLDER_LEN: usize = 200;
/// Maximum UTF-8 byte length of `LicensePayload::license_id`.
pub const MAX_LICENSE_ID_LEN: usize = 100;
/// Exact length of an Ed25519 signature in bytes.
pub const ED25519_SIG_LEN: usize = 64;
/// Exact length of an Ed25519 public key in bytes.
pub const ED25519_PUBKEY_LEN: usize = 32;

/// Maximum simultaneous connected devices on the `Free` tier.
pub const FREE_MAX_DEVICES: u32 = 2;
/// Minimum non-zero `max_devices` value allowed on a `Pro` license.
pub const PRO_MIN_LIMITED_DEVICES: u32 = 3;
/// Minimum non-zero `max_devices` value allowed on a `Team` license.
pub const TEAM_MIN_DEVICES: u32 = 10;

/// Duration of the first-launch Pro trial in days.
pub const TRIAL_DURATION_DAYS: u64 = 14;
/// Seconds in one UTC calendar day.
pub const SECS_PER_DAY: u64 = 86_400;
/// Duration of the first-launch Pro trial in seconds.
pub const TRIAL_DURATION_SECS: u64 = TRIAL_DURATION_DAYS * SECS_PER_DAY;
/// Maximum tolerated backward wall-clock skew before clock rollback protection triggers (24 h).
pub const CLOCK_ROLLBACK_TOLERANCE_SECS: u64 = SECS_PER_DAY;

/// Errors returned while validating, verifying, or signing a Bridge license key.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LicenseError {
    #[error("license key is empty")]
    EmptyToken,
    #[error("license key exceeds maximum length ({len} > {max} bytes)")]
    TokenTooLong { len: usize, max: usize },
    #[error("invalid license key format (expected BRIDGE-PRO-<payload>.<signature>)")]
    InvalidFormat,
    #[error("invalid base64url encoding in license key")]
    InvalidBase64Url,
    #[error("invalid Ed25519 signature length ({actual} bytes, expected 64)")]
    InvalidSignatureLength { actual: usize },
    #[error("invalid license signature")]
    InvalidSignature,
    #[error("invalid license payload JSON: {0}")]
    InvalidJson(String),
    #[error("unsupported license schema version: {0}")]
    UnsupportedVersion(u8),
    #[error("invalid license payload field: {0}")]
    InvalidField(&'static str),
    #[error("license expired at unix timestamp {expired_at}")]
    Expired { expired_at: u64 },
    #[error("system clock appears rolled back before license issue time ({issued_at})")]
    ClockRollback { issued_at: u64 },
    #[error("invalid Ed25519 signing key: {0}")]
    InvalidSigningKey(String),
}

/// Paid license plan encoded inside a signed [`LicensePayload`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LicensePlan {
    Pro,
    Team,
}

impl LicensePlan {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pro => "pro",
            Self::Team => "team",
        }
    }

    /// Default `max_devices` value for this plan (`0` = unlimited for Pro, `10` for Team).
    pub const fn default_max_devices(self) -> u32 {
        match self {
            Self::Pro => 0,
            Self::Team => TEAM_MIN_DEVICES,
        }
    }
}

impl fmt::Display for LicensePlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for LicensePlan {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pro" => Ok(Self::Pro),
            "team" => Ok(Self::Team),
            other => Err(format!("unknown plan `{other}` (expected `pro` or `team`)")),
        }
    }
}

/// Canonical JSON payload signed inside a `BRIDGE-PRO-...` license token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicensePayload {
    /// Schema version; must be `1`.
    pub v: u8,
    /// License plan (`"pro"` or `"team"`).
    pub plan: LicensePlan,
    /// Human-readable licensee name or email (non-empty, `<= 200` UTF-8 bytes).
    pub holder: String,
    /// Unique license identifier (non-empty, `<= 100` UTF-8 bytes).
    pub license_id: String,
    /// Issue timestamp in Unix seconds.
    pub issued_at: u64,
    /// Optional expiration timestamp in Unix seconds (`None` = lifetime).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    /// Maximum simultaneous connected devices (`0` = unlimited; `pro`: `0` or `>= 3`; `team`: `0` or `>= 10`).
    pub max_devices: u32,
}

impl LicensePayload {
    /// Validates all schema constraints and prevents overflow/inconsistent timestamps.
    pub fn validate(&self) -> Result<(), LicenseError> {
        if self.v != SCHEMA_VERSION {
            return Err(LicenseError::UnsupportedVersion(self.v));
        }
        if self.holder.trim().is_empty() || self.holder.len() > MAX_HOLDER_LEN {
            return Err(LicenseError::InvalidField(
                "holder must be non-empty and at most 200 bytes",
            ));
        }
        if self.holder.chars().any(char::is_control) {
            return Err(LicenseError::InvalidField(
                "holder must not contain control characters",
            ));
        }
        if self.license_id.trim().is_empty() || self.license_id.len() > MAX_LICENSE_ID_LEN {
            return Err(LicenseError::InvalidField(
                "license_id must be non-empty and at most 100 bytes",
            ));
        }
        if self.license_id.chars().any(char::is_control) {
            return Err(LicenseError::InvalidField(
                "license_id must not contain control characters",
            ));
        }
        if let Some(exp) = self.expires_at
            && self.issued_at > exp
        {
            return Err(LicenseError::InvalidField(
                "issued_at must not be later than expires_at",
            ));
        }
        match self.plan {
            LicensePlan::Pro => {
                if self.max_devices != 0 && self.max_devices < PRO_MIN_LIMITED_DEVICES {
                    return Err(LicenseError::InvalidField(
                        "pro max_devices must be 0 (unlimited) or at least 3",
                    ));
                }
            }
            LicensePlan::Team => {
                if self.max_devices != 0 && self.max_devices < TEAM_MIN_DEVICES {
                    return Err(LicenseError::InvalidField(
                        "team max_devices must be 0 (unlimited) or at least 10",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Returns `true` when this license has an expiration timestamp that has been reached,
    /// or when an expiring license is evaluated with the system clock rolled back more than
    /// [`CLOCK_ROLLBACK_TOLERANCE_SECS`] before `issued_at`.
    pub fn is_expired(&self, now_unix: u64) -> bool {
        self.expires_at.is_some_and(|exp| {
            now_unix >= exp
                || now_unix.saturating_add(CLOCK_ROLLBACK_TOLERANCE_SECS) < self.issued_at
        })
    }
}

/// High-level tier name exposed via IPC, CLI, and FFI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LicenseTier {
    Free,
    Trial,
    Pro,
    Team,
}

impl LicenseTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Trial => "trial",
            Self::Pro => "pro",
            Self::Team => "team",
        }
    }
}

impl fmt::Display for LicenseTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Effective feature entitlements derived from a [`LicenseState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entitlements {
    /// Maximum simultaneous connected peers (`0` = unlimited, `2` on `Free`).
    pub max_connected_peers: u32,
    /// Full Fleet Control (bulk power/commands across fleet).
    pub fleet_control_enabled: bool,
    /// Advanced multi-port / multi-peer MIDI routing.
    pub advanced_midi_enabled: bool,
    /// Commercial usage rights.
    pub commercial_use_allowed: bool,
}

impl Entitlements {
    pub const fn free() -> Self {
        Self {
            max_connected_peers: FREE_MAX_DEVICES,
            fleet_control_enabled: false,
            advanced_midi_enabled: false,
            commercial_use_allowed: false,
        }
    }

    pub const fn pro_trial() -> Self {
        Self {
            max_connected_peers: 0,
            fleet_control_enabled: true,
            advanced_midi_enabled: true,
            commercial_use_allowed: true,
        }
    }

    pub const fn for_payload(payload: &LicensePayload) -> Self {
        Self {
            max_connected_peers: payload.max_devices,
            fleet_control_enabled: true,
            advanced_midi_enabled: true,
            commercial_use_allowed: true,
        }
    }

    /// Returns `true` if `connected_peers` simultaneous devices are permitted under this tier.
    pub const fn allows_peer_count(&self, connected_peers: usize) -> bool {
        self.max_connected_peers == 0 || connected_peers <= self.max_connected_peers as usize
    }
}

/// Resolved offline license state at a given point in time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LicenseState {
    /// Free tier (either trial ended or a previously activated license expired).
    Free {
        /// Set when an activated signed license has expired and softly fallen back to `Free`.
        expired_license: Option<LicensePayload>,
    },
    /// Active 14-day Pro trial started at first launch.
    ProTrial {
        trial_started_at: u64,
        trial_days_left: u32,
    },
    /// Active verified Pro license.
    Pro(LicensePayload),
    /// Active verified Team license.
    Team(LicensePayload),
}

impl LicenseState {
    pub const fn tier(&self) -> LicenseTier {
        match self {
            Self::Free { .. } => LicenseTier::Free,
            Self::ProTrial { .. } => LicenseTier::Trial,
            Self::Pro(_) => LicenseTier::Pro,
            Self::Team(_) => LicenseTier::Team,
        }
    }

    /// Returns `true` when Pro/Team capabilities are currently active (`Trial`, `Pro`, or `Team`).
    pub const fn is_active(&self) -> bool {
        !matches!(self, Self::Free { .. })
    }

    pub const fn entitlements(&self) -> Entitlements {
        match self {
            Self::Free { .. } => Entitlements::free(),
            Self::ProTrial { .. } => Entitlements::pro_trial(),
            Self::Pro(p) | Self::Team(p) => Entitlements::for_payload(p),
        }
    }

    pub fn payload(&self) -> Option<&LicensePayload> {
        match self {
            Self::Free { expired_license } => expired_license.as_ref(),
            Self::ProTrial { .. } => None,
            Self::Pro(p) | Self::Team(p) => Some(p),
        }
    }

    pub fn holder(&self) -> Option<&str> {
        self.payload().map(|p| p.holder.as_str())
    }

    pub fn license_id(&self) -> Option<&str> {
        self.payload().map(|p| p.license_id.as_str())
    }

    pub fn expires_at(&self) -> Option<u64> {
        self.payload().and_then(|p| p.expires_at)
    }

    pub const fn trial_days_left(&self) -> u32 {
        match self {
            Self::ProTrial {
                trial_days_left, ..
            } => *trial_days_left,
            _ => 0,
        }
    }

    /// Returns `true` when a previously valid signed license is now expired (softly downgraded to `Free`).
    pub const fn expired_license(&self) -> bool {
        matches!(
            self,
            Self::Free {
                expired_license: Some(_)
            }
        )
    }

    pub const fn allows_peer_count(&self, connected_peers: usize) -> bool {
        self.entitlements().allows_peer_count(connected_peers)
    }

    pub const fn allows_fleet_control(&self) -> bool {
        self.entitlements().fleet_control_enabled
    }
}

/// Builds the exact domain-separated message signed by Ed25519.
pub fn signing_message(payload_b64: &str) -> Vec<u8> {
    let mut msg = Vec::with_capacity(SIGNING_DOMAIN.len() + payload_b64.len());
    msg.extend_from_slice(SIGNING_DOMAIN);
    msg.extend_from_slice(payload_b64.as_bytes());
    msg
}

/// Verifies a license token offline against the embedded production public key in [`pubkey::PUBLIC_KEY`]
/// and checks expiration against `now_unix`.
pub fn verify(token: &str, now_unix: u64) -> Result<LicensePayload, LicenseError> {
    verify_with_public_key(token, pubkey::public_key(), now_unix)
}

/// Verifies a license token against `public_key` and checks expiration against `now_unix`.
pub fn verify_with_public_key(
    token: &str,
    public_key: &[u8; ED25519_PUBKEY_LEN],
    now_unix: u64,
) -> Result<LicensePayload, LicenseError> {
    let payload = verify_signature_with_public_key(token, public_key)?;
    if let Some(exp) = payload.expires_at {
        if now_unix >= exp {
            return Err(LicenseError::Expired { expired_at: exp });
        }
        if now_unix.saturating_add(CLOCK_ROLLBACK_TOLERANCE_SECS) < payload.issued_at {
            return Err(LicenseError::ClockRollback {
                issued_at: payload.issued_at,
            });
        }
    }
    Ok(payload)
}

/// Verifies token format, canonical base64url, Ed25519 signature, JSON parsing, and schema constraints
/// WITHOUT checking expiration against wall-clock time.
pub fn verify_signature_with_public_key(
    token: &str,
    public_key: &[u8; ED25519_PUBKEY_LEN],
) -> Result<LicensePayload, LicenseError> {
    // Reject arbitrarily large inputs (including whitespace-padded bombs) before scanning or decoding.
    if token.len() > MAX_TOKEN_LEN + 64 {
        return Err(LicenseError::TokenTooLong {
            len: token.len(),
            max: MAX_TOKEN_LEN,
        });
    }
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(LicenseError::EmptyToken);
    }
    if trimmed.len() > MAX_TOKEN_LEN {
        return Err(LicenseError::TokenTooLong {
            len: trimmed.len(),
            max: MAX_TOKEN_LEN,
        });
    }
    let Some(body) = trimmed.strip_prefix(LICENSE_PREFIX) else {
        return Err(LicenseError::InvalidFormat);
    };
    let Some((payload_b64, sig_b64)) = body.split_once('.') else {
        return Err(LicenseError::InvalidFormat);
    };
    if payload_b64.is_empty() || sig_b64.is_empty() || sig_b64.contains('.') {
        return Err(LicenseError::InvalidFormat);
    }

    let sig_bytes = base64url::decode(sig_b64).map_err(|_| LicenseError::InvalidBase64Url)?;
    if sig_bytes.len() != ED25519_SIG_LEN {
        return Err(LicenseError::InvalidSignatureLength {
            actual: sig_bytes.len(),
        });
    }

    // Validate payload base64url before signature check to guarantee canonical encoding.
    let payload_bytes =
        base64url::decode(payload_b64).map_err(|_| LicenseError::InvalidBase64Url)?;

    // Cryptographically authenticate the exact base64url payload before parsing JSON.
    let msg = signing_message(payload_b64);
    let verifier = UnparsedPublicKey::new(&ED25519, public_key);
    verifier
        .verify(&msg, &sig_bytes)
        .map_err(|_| LicenseError::InvalidSignature)?;

    let payload: LicensePayload = serde_json::from_slice(&payload_bytes)
        .map_err(|e| LicenseError::InvalidJson(e.to_string()))?;
    payload.validate()?;
    Ok(payload)
}

/// Evaluates the effective [`LicenseState`] using the embedded production public key.
pub fn evaluate_state(
    trial_started_at: u64,
    license_key: Option<&str>,
    now_unix: u64,
) -> LicenseState {
    evaluate_state_with_public_key(
        trial_started_at,
        license_key,
        pubkey::public_key(),
        now_unix,
    )
}

/// Evaluates the effective [`LicenseState`] using an explicit Ed25519 `public_key`.
///
/// Priority:
/// 1. If a syntactically & cryptographically valid `license_key` is present:
///    - Active if unexpired (`Pro` / `Team`).
///    - Soft fallback to `Free { expired_license: Some(payload) }` if expired.
/// 2. Otherwise, if `now_unix` is within 14 days of `trial_started_at`, returns `ProTrial`.
/// 3. Otherwise, softly transitions to `Free { expired_license: None }` without blocking core features.
pub fn evaluate_state_with_public_key(
    trial_started_at: u64,
    license_key: Option<&str>,
    public_key: &[u8; ED25519_PUBKEY_LEN],
    now_unix: u64,
) -> LicenseState {
    if let Some(raw) = license_key
        && !raw.trim().is_empty()
        && let Ok(payload) = verify_signature_with_public_key(raw, public_key)
    {
        if payload.is_expired(now_unix) {
            return LicenseState::Free {
                expired_license: Some(payload),
            };
        }
        return match payload.plan {
            LicensePlan::Pro => LicenseState::Pro(payload),
            LicensePlan::Team => LicenseState::Team(payload),
        };
    }

    // Reject uninitialized trial_started_at == 0 or tampered/rolled-back clocks far before trial start.
    if trial_started_at == 0
        || now_unix.saturating_add(CLOCK_ROLLBACK_TOLERANCE_SECS) < trial_started_at
    {
        return LicenseState::Free {
            expired_license: None,
        };
    }

    let elapsed = now_unix.saturating_sub(trial_started_at);
    if elapsed < TRIAL_DURATION_SECS {
        let remaining = TRIAL_DURATION_SECS - elapsed;
        let days_left = remaining.div_ceil(SECS_PER_DAY) as u32;
        return LicenseState::ProTrial {
            trial_started_at,
            trial_days_left: days_left,
        };
    }

    LicenseState::Free {
        expired_license: None,
    }
}

/// Loads an Ed25519 key pair from PKCS#8 DER bytes (supports both RFC 8410 v1 and v2).
pub fn key_pair_from_pkcs8(pkcs8_der: &[u8]) -> Result<Ed25519KeyPair, LicenseError> {
    Ed25519KeyPair::from_pkcs8(pkcs8_der)
        .or_else(|_| Ed25519KeyPair::from_pkcs8_maybe_unchecked(pkcs8_der))
        .map_err(|e| LicenseError::InvalidSigningKey(e.to_string()))
}

/// Extracts the 32-byte raw Ed25519 public key from PKCS#8 DER bytes.
pub fn public_key_from_pkcs8(pkcs8_der: &[u8]) -> Result<[u8; ED25519_PUBKEY_LEN], LicenseError> {
    let kp = key_pair_from_pkcs8(pkcs8_der)?;
    let raw = kp.public_key().as_ref();
    raw.try_into()
        .map_err(|_| LicenseError::InvalidSigningKey("unexpected public key length".into()))
}

/// Validates and signs `payload` using PKCS#8 DER bytes, returning a `BRIDGE-PRO-...` token.
pub fn sign_payload_pkcs8(
    payload: &LicensePayload,
    pkcs8_der: &[u8],
) -> Result<String, LicenseError> {
    let kp = key_pair_from_pkcs8(pkcs8_der)?;
    sign_payload_with_key_pair(payload, &kp)
}

/// Validates and signs `payload` using an already loaded `Ed25519KeyPair`.
pub fn sign_payload_with_key_pair(
    payload: &LicensePayload,
    key_pair: &Ed25519KeyPair,
) -> Result<String, LicenseError> {
    payload.validate()?;
    let json = serde_json::to_vec(payload).map_err(|e| LicenseError::InvalidJson(e.to_string()))?;
    let payload_b64 = base64url::encode(&json);
    let msg = signing_message(&payload_b64);
    let sig = key_pair.sign(&msg);
    let sig_b64 = base64url::encode(sig.as_ref());
    Ok(format!("{LICENSE_PREFIX}{payload_b64}.{sig_b64}"))
}

#[cfg(test)]
mod tests {
    use ring::rand::SystemRandom;

    use super::*;

    fn test_keypair() -> (Vec<u8>, [u8; 32]) {
        let rng = SystemRandom::new();
        let doc = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let der = doc.as_ref().to_vec();
        let pubkey = public_key_from_pkcs8(&der).unwrap();
        (der, pubkey)
    }

    fn sample_payload(plan: LicensePlan, expires_at: Option<u64>) -> LicensePayload {
        LicensePayload {
            v: SCHEMA_VERSION,
            plan,
            holder: "Alice Developer <alice@example.com>".into(),
            license_id: "lic_test_001".into(),
            issued_at: 1_700_000_000,
            expires_at,
            max_devices: plan.default_max_devices(),
        }
    }

    #[test]
    fn valid_pro_lifetime_and_expiring_and_team_licenses() {
        let (pkcs8, pubkey) = test_keypair();
        let now = 1_700_001_000;

        // Pro lifetime
        let pro_life = sample_payload(LicensePlan::Pro, None);
        let token = sign_payload_pkcs8(&pro_life, &pkcs8).unwrap();
        assert!(token.starts_with(LICENSE_PREFIX));
        let verified = verify_with_public_key(&token, &pubkey, now).unwrap();
        assert_eq!(verified, pro_life);

        // Whitespace trimming around token works for copy-paste UX
        let padded = format!("  {token}\r\n");
        assert_eq!(
            verify_with_public_key(&padded, &pubkey, now).unwrap(),
            pro_life
        );

        // Pro expiring (still valid)
        let pro_exp = sample_payload(LicensePlan::Pro, Some(1_700_100_000));
        let token_exp = sign_payload_pkcs8(&pro_exp, &pkcs8).unwrap();
        let verified_exp = verify_with_public_key(&token_exp, &pubkey, now).unwrap();
        assert_eq!(verified_exp, pro_exp);

        // Team license with 25 seats
        let mut team = sample_payload(LicensePlan::Team, Some(1_800_000_000));
        team.max_devices = 25;
        let token_team = sign_payload_pkcs8(&team, &pkcs8).unwrap();
        let verified_team = verify_with_public_key(&token_team, &pubkey, now).unwrap();
        assert_eq!(verified_team, team);
    }

    #[test]
    fn expired_license_fails_verify_and_softly_downgrades_to_free() {
        let (pkcs8, pubkey) = test_keypair();
        let payload = sample_payload(LicensePlan::Pro, Some(1_700_010_000));
        let token = sign_payload_pkcs8(&payload, &pkcs8).unwrap();

        // Exact expiration boundary counts as expired
        assert_eq!(
            verify_with_public_key(&token, &pubkey, 1_700_010_000),
            Err(LicenseError::Expired {
                expired_at: 1_700_010_000
            })
        );

        let state =
            evaluate_state_with_public_key(1_690_000_000, Some(&token), &pubkey, 1_700_020_000);
        assert_eq!(state.tier(), LicenseTier::Free);
        assert!(!state.is_active());
        assert!(state.expired_license());
        assert_eq!(state.holder(), Some(payload.holder.as_str()));
        assert_eq!(state.license_id(), Some("lic_test_001"));
        assert_eq!(state.expires_at(), Some(1_700_010_000));
        assert!(state.allows_peer_count(2));
        assert!(!state.allows_peer_count(3));
        assert!(!state.allows_fleet_control());
    }

    #[test]
    fn tampered_payload_and_wrong_signature_and_wrong_key_rejected() {
        let (pkcs8, pubkey) = test_keypair();
        let (_, other_pubkey) = test_keypair();
        let payload = sample_payload(LicensePlan::Pro, None);
        let token = sign_payload_pkcs8(&payload, &pkcs8).unwrap();

        // Wrong public key
        assert_eq!(
            verify_with_public_key(&token, &other_pubkey, 1_700_001_000),
            Err(LicenseError::InvalidSignature)
        );

        // Tampered payload
        let body = token.strip_prefix(LICENSE_PREFIX).unwrap();
        let (p_b64, s_b64) = body.split_once('.').unwrap();
        let mut tampered_payload = payload.clone();
        tampered_payload.holder = "Evil Attacker".into();
        let fake_p_b64 = base64url::encode(&serde_json::to_vec(&tampered_payload).unwrap());
        let tampered_token = format!("{LICENSE_PREFIX}{fake_p_b64}.{s_b64}");
        assert_eq!(
            verify_with_public_key(&tampered_token, &pubkey, 1_700_001_000),
            Err(LicenseError::InvalidSignature)
        );

        // Corrupted signature byte
        let mut sig_bytes = base64url::decode(s_b64).unwrap();
        sig_bytes[0] ^= 0x01;
        let bad_sig_token = format!("{LICENSE_PREFIX}{p_b64}.{}", base64url::encode(&sig_bytes));
        assert_eq!(
            verify_with_public_key(&bad_sig_token, &pubkey, 1_700_001_000),
            Err(LicenseError::InvalidSignature)
        );
    }

    #[test]
    fn garbage_base64url_and_bad_format_rejected() {
        let (_, pubkey) = test_keypair();
        assert_eq!(
            verify_with_public_key("", &pubkey, 1_700_000_000),
            Err(LicenseError::EmptyToken)
        );
        assert_eq!(
            verify_with_public_key("NOT-A-BRIDGE-KEY", &pubkey, 1_700_000_000),
            Err(LicenseError::InvalidFormat)
        );
        assert_eq!(
            verify_with_public_key("BRIDGE-PRO-no_dot_here", &pubkey, 1_700_000_000),
            Err(LicenseError::InvalidFormat)
        );
        assert_eq!(
            verify_with_public_key("BRIDGE-PRO-a.b.c", &pubkey, 1_700_000_000),
            Err(LicenseError::InvalidFormat)
        );
        assert_eq!(
            verify_with_public_key("BRIDGE-PRO-***invalid***.!!!bad!!!", &pubkey, 1_700_000_000),
            Err(LicenseError::InvalidBase64Url)
        );
        // Valid base64url but wrong signature length
        assert_eq!(
            verify_with_public_key("BRIDGE-PRO-e30.Zm9v", &pubkey, 1_700_000_000),
            Err(LicenseError::InvalidSignatureLength { actual: 3 })
        );
    }

    #[test]
    fn wrong_schema_version_and_invalid_fields_rejected() {
        let (pkcs8, pubkey) = test_keypair();
        let kp = key_pair_from_pkcs8(&pkcs8).unwrap();

        // Manually sign a payload with v = 2 to verify the verifier rejects v != 1 even with a valid signature
        let bad_v = LicensePayload {
            v: 2,
            ..sample_payload(LicensePlan::Pro, None)
        };
        assert_eq!(bad_v.validate(), Err(LicenseError::UnsupportedVersion(2)));
        let b64 = base64url::encode(&serde_json::to_vec(&bad_v).unwrap());
        let sig = kp.sign(&signing_message(&b64));
        let token = format!("{LICENSE_PREFIX}{b64}.{}", base64url::encode(sig.as_ref()));
        assert_eq!(
            verify_with_public_key(&token, &pubkey, 1_700_001_000),
            Err(LicenseError::UnsupportedVersion(2))
        );

        // Empty holder
        let mut p = sample_payload(LicensePlan::Pro, None);
        p.holder = "   ".into();
        assert!(matches!(p.validate(), Err(LicenseError::InvalidField(_))));

        // Holder > 200 bytes
        let mut p = sample_payload(LicensePlan::Pro, None);
        p.holder = "a".repeat(201);
        assert!(matches!(p.validate(), Err(LicenseError::InvalidField(_))));

        // issued_at > expires_at
        let mut p = sample_payload(LicensePlan::Pro, Some(1_600_000_000));
        p.issued_at = 1_700_000_000;
        assert!(matches!(p.validate(), Err(LicenseError::InvalidField(_))));

        // Pro max_devices = 2 is invalid (must be 0 or >= 3)
        let mut p = sample_payload(LicensePlan::Pro, None);
        p.max_devices = 2;
        assert!(matches!(p.validate(), Err(LicenseError::InvalidField(_))));

        // Team max_devices = 5 is invalid (must be 0 or >= 10)
        let mut p = sample_payload(LicensePlan::Team, None);
        p.max_devices = 5;
        assert!(matches!(p.validate(), Err(LicenseError::InvalidField(_))));
    }

    #[test]
    fn trial_lifecycle_and_fair_free_vs_pro_gating() {
        let (pkcs8, pubkey) = test_keypair();
        let start = 1_700_000_000u64;

        // Day 0: 14 days left, unlimited devices, Fleet Control enabled
        let day0 = evaluate_state_with_public_key(start, None, &pubkey, start);
        assert_eq!(day0.tier(), LicenseTier::Trial);
        assert!(day0.is_active());
        assert_eq!(day0.trial_days_left(), 14);
        assert!(!day0.expired_license());
        assert!(day0.allows_peer_count(2));
        assert!(day0.allows_peer_count(3));
        assert!(day0.allows_peer_count(50));
        assert!(day0.allows_fleet_control());
        assert!(day0.entitlements().advanced_midi_enabled);

        // Day 13 + 23h: 1 day left
        let almost_end = evaluate_state_with_public_key(
            start,
            None,
            &pubkey,
            start + TRIAL_DURATION_SECS - 3600,
        );
        assert_eq!(almost_end.tier(), LicenseTier::Trial);
        assert_eq!(almost_end.trial_days_left(), 1);
        assert!(almost_end.allows_peer_count(5));

        // After 14 days: soft switch to Free (2 devices OK, 3rd requires Pro)
        let free =
            evaluate_state_with_public_key(start, None, &pubkey, start + TRIAL_DURATION_SECS);
        assert_eq!(free.tier(), LicenseTier::Free);
        assert!(!free.is_active());
        assert_eq!(free.trial_days_left(), 0);
        assert!(!free.expired_license());
        assert_eq!(free.entitlements().max_connected_peers, FREE_MAX_DEVICES);
        assert!(free.allows_peer_count(0));
        assert!(free.allows_peer_count(1));
        assert!(free.allows_peer_count(2));
        assert!(!free.allows_peer_count(3));
        assert!(!free.allows_fleet_control());
        assert!(!free.entitlements().advanced_midi_enabled);

        // Activating a Pro license unlocks unlimited devices and Fleet Control
        let pro_payload = sample_payload(LicensePlan::Pro, None);
        let token = sign_payload_pkcs8(&pro_payload, &pkcs8).unwrap();
        let pro = evaluate_state_with_public_key(
            start,
            Some(&token),
            &pubkey,
            start + TRIAL_DURATION_SECS + 1000,
        );
        assert_eq!(pro.tier(), LicenseTier::Pro);
        assert!(pro.is_active());
        assert_eq!(pro.entitlements().max_connected_peers, 0);
        assert!(pro.allows_peer_count(2));
        assert!(pro.allows_peer_count(3));
        assert!(pro.allows_peer_count(100));
        assert!(pro.allows_fleet_control());
        assert!(pro.entitlements().advanced_midi_enabled);
    }

    #[test]
    fn verifies_token_signed_by_typescript_webhook_service() {
        // Ephemeral test-only public key & token emitted by `services/license-webhook/src/license.ts`.
        let ts_pubkey: [u8; 32] = [
            0x6f, 0xc9, 0x29, 0xed, 0x29, 0xe6, 0x52, 0x6c, 0x45, 0x73, 0xc5, 0x00, 0xa5, 0x7a,
            0x6c, 0xfe, 0xc1, 0x0c, 0x0f, 0x16, 0xbf, 0xa7, 0xb7, 0x1f, 0x2f, 0x4a, 0xc1, 0x90,
            0xc6, 0x41, 0x1c, 0xcb,
        ];
        let ts_token = "BRIDGE-PRO-eyJ2IjoxLCJwbGFuIjoicHJvIiwiaG9sZGVyIjoiVFMgV2ViaG9vayBDcm9zcyBWZWN0b3IiLCJsaWNlbnNlX2lkIjoibGljX3RzX3ZlY3Rvcl8wMSIsImlzc3VlZF9hdCI6MTc2MDAwMDAwMCwiZXhwaXJlc19hdCI6MTc5MTUzNjAwMCwibWF4X2RldmljZXMiOjB9.FXBSZSnubSPmoCldh24P0Re4SgX1zvPBpQmj9pEXmvYQDhvVXePlaB_nGHT44mwMe3DJEXKb_ZCHDyu_mSw3BA";

        let verified = verify_with_public_key(ts_token, &ts_pubkey, 1_760_000_500).unwrap();
        assert_eq!(verified.v, 1);
        assert_eq!(verified.plan, LicensePlan::Pro);
        assert_eq!(verified.holder, "TS Webhook Cross Vector");
        assert_eq!(verified.license_id, "lic_ts_vector_01");
        assert_eq!(verified.issued_at, 1_760_000_000);
        assert_eq!(verified.expires_at, Some(1_791_536_000));
        assert_eq!(verified.max_devices, 0);
    }

    #[test]
    fn clock_rollback_overflow_and_oversized_token_hardening() {
        let (pkcs8, pubkey) = test_keypair();
        let now = 1_760_000_000u64;

        // 1. Oversized raw token (and whitespace-padded bomb) rejected before base64 decoding.
        let huge = format!("{}BRIDGE-PRO-a.b", " ".repeat(MAX_TOKEN_LEN + 100));
        assert!(matches!(
            verify_with_public_key(&huge, &pubkey, now),
            Err(LicenseError::TokenTooLong { .. })
        ));
        let long_body = format!(
            "BRIDGE-PRO-{}.{}",
            "A".repeat(MAX_TOKEN_LEN),
            "B".repeat(86)
        );
        assert!(matches!(
            verify_with_public_key(&long_body, &pubkey, now),
            Err(LicenseError::TokenTooLong { .. })
        ));

        // 2. Tampered future trial_started_at (u64::MAX) or severe clock rollback -> Free (not infinite trial).
        assert_eq!(
            evaluate_state_with_public_key(u64::MAX, None, &pubkey, now).tier(),
            LicenseTier::Free
        );
        assert_eq!(
            evaluate_state_with_public_key(
                now + CLOCK_ROLLBACK_TOLERANCE_SECS + 1,
                None,
                &pubkey,
                now
            )
            .tier(),
            LicenseTier::Free
        );
        assert_eq!(
            evaluate_state_with_public_key(0, None, &pubkey, 0).tier(),
            LicenseTier::Free
        );
        // Modest NTP backward skew (< 24h) preserves active trial without false lockout.
        let mild_skew = evaluate_state_with_public_key(now + 300, None, &pubkey, now);
        assert_eq!(mild_skew.tier(), LicenseTier::Trial);
        assert_eq!(mild_skew.trial_days_left(), 14);

        // 3. Expiring license with clock rolled back far before issued_at is rejected/downgraded.
        let exp_payload = LicensePayload {
            v: SCHEMA_VERSION,
            plan: LicensePlan::Pro,
            holder: "Rollback Tester".into(),
            license_id: "lic_rollback_01".into(),
            issued_at: now,
            expires_at: Some(now + 30 * SECS_PER_DAY),
            max_devices: 0,
        };
        let exp_token = sign_payload_pkcs8(&exp_payload, &pkcs8).unwrap();
        assert_eq!(
            verify_with_public_key(&exp_token, &pubkey, now - CLOCK_ROLLBACK_TOLERANCE_SECS - 1),
            Err(LicenseError::ClockRollback { issued_at: now })
        );
        let rolled_back_state = evaluate_state_with_public_key(
            now,
            Some(&exp_token),
            &pubkey,
            now - CLOCK_ROLLBACK_TOLERANCE_SECS - 10,
        );
        assert_eq!(rolled_back_state.tier(), LicenseTier::Free);
        assert!(rolled_back_state.expired_license());

        // 4. u64::MAX expires_at handles boundary without overflow.
        let max_exp = LicensePayload {
            expires_at: Some(u64::MAX),
            ..exp_payload
        };
        let max_token = sign_payload_pkcs8(&max_exp, &pkcs8).unwrap();
        assert!(verify_with_public_key(&max_token, &pubkey, now).is_ok());
        assert_eq!(
            verify_with_public_key(&max_token, &pubkey, u64::MAX),
            Err(LicenseError::Expired {
                expired_at: u64::MAX
            })
        );
    }
}
