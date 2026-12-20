//! Domain types and protocol conversions for Deadbolt autofill integration.

use std::fmt;

use deadbolt_proto::daemon::{
    ErrorCode, PROTOCOL_VERSION, SiteField, SiteLogin, SitePasskey, SiteValues, Status, Verify,
};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

/// Live status of the local Deadbolt daemon and vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VaultStatus {
    /// Daemon is running and the vault is unlocked.
    Ready,
    /// Daemon is running, but the vault is locked (or not yet initialized).
    Locked {
        /// Whether Touch ID / quick unlock can unlock without the app window.
        touch_id_ready: bool,
    },
    /// No Deadbolt daemon is reachable on `daemon.sock`.
    NotRunning,
    /// A running daemon speaks an incompatible control protocol version.
    ProtocolMismatch { expected: u32, found: u32 },
}

impl VaultStatus {
    /// Maps a [`deadbolt_proto::daemon::Status`] reply into [`VaultStatus`].
    pub fn from_daemon_status(status: &Status) -> Self {
        if status.protocol != PROTOCOL_VERSION {
            return Self::ProtocolMismatch {
                expected: PROTOCOL_VERSION,
                found: status.protocol,
            };
        }
        if status.initialized && status.unlocked {
            Self::Ready
        } else {
            Self::Locked {
                touch_id_ready: status.initialized
                    && (status.touch_id_ready || status.quick_unlock_ready),
            }
        }
    }
}

impl From<&Status> for VaultStatus {
    fn from(status: &Status) -> Self {
        Self::from_daemon_status(status)
    }
}

/// Outcome of an unlock attempt via [`crate::backend::DeadboltBackend::unlock`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnlockOutcome {
    /// The vault is now unlocked (already unlocked or unlocked via Touch ID).
    Unlocked,
    /// Deadbolt's own app window was asked to come forward for passphrase entry.
    AppActivated {
        /// `true` if Deadbolt's desktop window received the activation signal;
        /// `false` if no app watcher was attached (`Reply::NoApp`).
        app_running: bool,
    },
}

/// Metadata summary of a login saved in Deadbolt for a site (no secret values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginSummary {
    /// Canonical Deadbolt login reference (`<vault_id>:<item_id>`).
    pub login_ref: String,
    /// Display name of the vault containing this login.
    pub vault: String,
    /// Login title.
    pub title: String,
    /// Associated username, if any.
    pub username: Option<String>,
    /// Whether the login has a password field.
    pub has_password: bool,
    /// Whether the login has an OTP / 2FA secret configured.
    pub has_otp: bool,
    /// Saved URLs matching the requested site.
    pub urls: Vec<String>,
}

impl From<SiteLogin> for LoginSummary {
    fn from(login: SiteLogin) -> Self {
        Self {
            login_ref: login.login.to_string(),
            vault: login.vault,
            title: login.title,
            username: login.username,
            has_password: login.has_password,
            has_otp: login.has_otp,
            urls: login.urls,
        }
    }
}

/// Credentials fetched for autofill; wiped from memory on drop.
#[derive(Clone, Default, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct FillValues {
    pub username: Option<String>,
    pub password: Option<String>,
    pub otp: Option<String>,
}

impl fmt::Debug for FillValues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FillValues")
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("otp", &self.otp.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl FillValues {
    /// Converts Deadbolt's wire [`SiteValues`] into a [`Zeroizing<FillValues>`].
    pub fn from_site_values(values: SiteValues) -> Zeroizing<Self> {
        Zeroizing::new(Self {
            username: values.username,
            password: values.password.map(|s| s.expose().to_owned()),
            otp: values.totp.map(|s| s.expose().to_owned()),
        })
    }
}

/// Field constraints passed to Deadbolt's site-aware password generator.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerateRules {
    pub rules: Option<String>,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    pub allowed: Option<String>,
}

impl From<GenerateRules> for SiteField {
    fn from(rules: GenerateRules) -> Self {
        Self {
            rules: rules.rules,
            min_length: rules.min_length,
            max_length: rules.max_length,
            allowed: rules.allowed,
        }
    }
}

/// Generated password candidate from Deadbolt; wiped from memory on drop.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct GeneratedPassword {
    /// Candidate identifier for `keep_generated_password` / `drop_generated_password`.
    pub id: String,
    pub password: String,
}

impl fmt::Debug for GeneratedPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeneratedPassword")
            .field("id", &self.id)
            .field("password", &"<redacted>")
            .finish()
    }
}

/// Comparison result for a form submission against saved Deadbolt logins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubmitCheckResult {
    /// Matches an existing saved login with the same password.
    Match,
    /// No saved login exists for the submitted username/site.
    New,
    /// Matches an existing saved login whose password changed.
    Changed { login_ref: String },
    /// Submission was ignored (e.g. empty password or ignored origin).
    Ignored,
}

/// Result of saving or updating a login in Deadbolt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedLogin {
    pub login_ref: String,
    pub created: bool,
}

/// WebAuthn user-verification requirement forwarded to Deadbolt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PasskeyVerify {
    Required,
    #[default]
    Preferred,
    Discouraged,
}

impl PasskeyVerify {
    pub fn from_webauthn_str(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("required") => Self::Required,
            Some("discouraged") => Self::Discouraged,
            _ => Self::Preferred,
        }
    }
}

impl From<PasskeyVerify> for Verify {
    fn from(value: PasskeyVerify) -> Self {
        match value {
            PasskeyVerify::Required => Self::Required,
            PasskeyVerify::Preferred => Self::Preferred,
            PasskeyVerify::Discouraged => Self::Discouraged,
        }
    }
}

/// Metadata summary of a passkey saved in Deadbolt (no private key material).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeySummary {
    /// Canonical Deadbolt item reference (`<vault_id>:<item_id>`).
    pub passkey_ref: String,
    /// Display name of the vault containing this passkey.
    pub vault: String,
    /// Base64url credential ID.
    pub credential_id: String,
    /// Associated username, if any.
    pub username: Option<String>,
    /// Date created (`YYYY-MM-DD`), if known.
    pub created: Option<String>,
}

impl From<SitePasskey> for PasskeySummary {
    fn from(value: SitePasskey) -> Self {
        Self {
            passkey_ref: value.passkey.to_string(),
            vault: value.vault,
            credential_id: value.credential_id,
            username: value.username,
            created: value.created,
        }
    }
}

/// Result of listing passkeys for an origin / RP ID (`PasskeyList`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyListResult {
    pub rp_id: String,
    pub passkeys: Vec<PasskeySummary>,
    pub can_verify: bool,
    pub can_verify_passphrase: bool,
}

/// Parameters for creating and storing a passkey in Deadbolt (`PasskeyCreate`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyCreateParams {
    pub origin: String,
    pub rp_id: Option<String>,
    pub challenge: String,
    pub user_id: String,
    pub user_name: String,
    pub user_display_name: String,
    pub exclude: Vec<String>,
    pub verify: PasskeyVerify,
}

/// Registration attestation returned by Deadbolt after `PasskeyCreate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyCreatedResult {
    pub passkey_ref: String,
    pub credential_id: String,
    pub client_data_json: String,
    pub attestation_object: String,
    pub authenticator_data: String,
    pub public_key: String,
    pub verified: bool,
}

/// Parameters for signing a WebAuthn assertion in Deadbolt (`PasskeyGet`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyGetParams {
    pub origin: String,
    pub rp_id: Option<String>,
    pub passkey_ref: String,
    pub challenge: String,
    pub verify: PasskeyVerify,
}

/// Assertion signature returned by Deadbolt after `PasskeyGet`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyAssertionResult {
    pub credential_id: String,
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
    pub user_handle: String,
    pub verified: bool,
}

/// Errors returned by [`crate::backend::DeadboltBackend`] operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeadboltError {
    #[error("origin is not eligible for Deadbolt autofill: {origin}")]
    IneligibleOrigin { origin: String },

    #[error("invalid login reference: {login_ref}")]
    InvalidLoginRef { login_ref: String },

    #[error("Deadbolt daemon is not running")]
    NotRunning,

    #[error("Deadbolt vault is locked (touch_id_ready: {touch_id_ready})")]
    Locked { touch_id_ready: bool },

    #[error("Deadbolt vault is not initialized")]
    NotInitialized,

    #[error("Deadbolt protocol mismatch: expected v{expected}, found v{found}")]
    ProtocolMismatch { expected: u32, found: u32 },

    #[error("requested login was not found")]
    NotFound,

    #[error("login does not match site origin")]
    DomainMismatch,

    #[error("an excluded passkey is already saved for this site")]
    AlreadyExists,

    #[error("generated password does not meet site strength requirements")]
    WeakPassword,

    #[error("Deadbolt unlock or approval was cancelled")]
    Cancelled,

    #[error("Deadbolt request denied or rate-limited: {message}")]
    Denied { message: String },

    #[error("Deadbolt daemon failed peer verification: {message}")]
    UnverifiedDaemon { message: String },

    #[error("unexpected reply from Deadbolt daemon: {expected}")]
    UnexpectedReply { expected: &'static str },

    #[error("Deadbolt IPC error: {message}")]
    Ipc { message: String },
}

impl DeadboltError {
    pub(crate) fn from_client_error(err: deadbolt_client::Error, touch_id_ready: bool) -> Self {
        use deadbolt_client::Error as ClientError;
        match err {
            ClientError::Connect(..) | ClientError::Closed => Self::NotRunning,
            ClientError::NewerDaemon(id) | ClientError::MismatchedDaemon(id) => {
                Self::ProtocolMismatch {
                    expected: PROTOCOL_VERSION,
                    found: id.protocol,
                }
            }
            ClientError::UncheckedDaemon(message) | ClientError::UnverifiedDaemon(message) => {
                Self::UnverifiedDaemon { message }
            }
            ClientError::Daemon(daemon) => match daemon.code {
                ErrorCode::Locked => Self::Locked { touch_id_ready },
                ErrorCode::NotInitialized => Self::NotInitialized,
                ErrorCode::NotFound => Self::NotFound,
                ErrorCode::DomainMismatch => Self::DomainMismatch,
                ErrorCode::Exists => Self::AlreadyExists,
                ErrorCode::Version => Self::ProtocolMismatch {
                    expected: PROTOCOL_VERSION,
                    found: 0,
                },
                ErrorCode::Weak => Self::WeakPassword,
                ErrorCode::Cancelled => Self::Cancelled,
                ErrorCode::Denied | ErrorCode::RateLimited | ErrorCode::Forbidden => Self::Denied {
                    message: daemon.message,
                },
                _ => Self::Ipc {
                    message: daemon.message,
                },
            },
            ClientError::Io(io_err)
                if matches!(
                    io_err.kind(),
                    std::io::ErrorKind::ConnectionRefused
                        | std::io::ErrorKind::NotFound
                        | std::io::ErrorKind::BrokenPipe
                        | std::io::ErrorKind::ConnectionReset
                ) =>
            {
                Self::NotRunning
            }
            other => Self::Ipc {
                message: other.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deadbolt_proto::daemon::{CallerClass, CallerInfo, Check, Secret, UnlockMethod};

    fn sample_status() -> Status {
        Status {
            pid: 4242,
            version: "0.1.0".into(),
            protocol: PROTOCOL_VERSION,
            program: Some("deadbolt".into()),
            home: "/tmp/deadbolt".into(),
            initialized: true,
            unlocked: true,
            locks_in_secs: Some(600),
            unlock_timeout_secs: Some(600),
            lock_on_sleep: true,
            lock_on_screen_lock: true,
            breach_checks_enabled: false,
            clipboard_clear_secs: 30,
            auto_approve_vaults: Vec::new(),
            device: None,
            vaults: Vec::new(),
            peers_online: 0,
            peers: 0,
            touch_id_available: true,
            enclave_available: true,
            unlock_method: UnlockMethod::TouchId,
            passphrase_after_secs: None,
            touch_id_enabled: true,
            touch_id_ready: false,
            touch_id_reset: false,
            quick_unlock_ready: false,
            quick_unlock_reset: false,
            v1_store: false,
            caller: CallerInfo {
                identified: true,
                reason: None,
                class: CallerClass::Caller,
                check: Check::Signature,
                pid: 1,
                pid_version: Some(1),
                uid: Some(501),
                program: None,
                signature: None,
                tty: None,
                started: None,
                session_started: None,
                ancestry: Vec::new(),
                label: "test".into(),
            },
            update: None,
            telemetry_endpoint: None,
            telemetry_dropped: 0,
        }
    }

    #[test]
    fn maps_daemon_status_to_vault_status() {
        let ready = sample_status();
        assert_eq!(VaultStatus::from(&ready), VaultStatus::Ready);

        let mut locked_touch = sample_status();
        locked_touch.unlocked = false;
        locked_touch.touch_id_ready = true;
        assert_eq!(
            VaultStatus::from(&locked_touch),
            VaultStatus::Locked {
                touch_id_ready: true
            }
        );

        let mut locked_quick = sample_status();
        locked_quick.unlocked = false;
        locked_quick.quick_unlock_ready = true;
        assert_eq!(
            VaultStatus::from(&locked_quick),
            VaultStatus::Locked {
                touch_id_ready: true
            }
        );

        let mut locked_passphrase = sample_status();
        locked_passphrase.unlocked = false;
        assert_eq!(
            VaultStatus::from(&locked_passphrase),
            VaultStatus::Locked {
                touch_id_ready: false
            }
        );

        let mut uninitialized = sample_status();
        uninitialized.initialized = false;
        uninitialized.unlocked = false;
        uninitialized.touch_id_ready = true;
        assert_eq!(
            VaultStatus::from(&uninitialized),
            VaultStatus::Locked {
                touch_id_ready: false
            }
        );

        let mut mismatch = sample_status();
        mismatch.protocol = PROTOCOL_VERSION + 1;
        assert_eq!(
            VaultStatus::from(&mismatch),
            VaultStatus::ProtocolMismatch {
                expected: PROTOCOL_VERSION,
                found: PROTOCOL_VERSION + 1,
            }
        );
    }

    #[test]
    fn fill_values_and_generated_password_redact_debug_and_zeroize() {
        let values = FillValues::from_site_values(SiteValues {
            username: Some("alex@example.com".into()),
            password: Some(Secret::new("super-secret-pw")),
            totp: Some(Secret::new("123456")),
        });
        let dbg = format!("{:?}", *values);
        let wrapper_dbg = format!("{values:?}");
        assert!(dbg.contains("alex@example.com"));
        assert!(!dbg.contains("super-secret-pw"));
        assert!(!dbg.contains("123456"));
        assert!(!wrapper_dbg.contains("super-secret-pw"));
        assert!(!wrapper_dbg.contains("123456"));
        assert!(dbg.contains("<redacted>"));

        let mut raw = FillValues {
            username: Some("u".into()),
            password: Some("secret-value".into()),
            otp: Some("654321".into()),
        };
        raw.zeroize();
        assert!(raw.username.as_deref().is_none_or(str::is_empty));
        assert!(raw.password.as_deref().is_none_or(str::is_empty));
        assert!(raw.otp.as_deref().is_none_or(str::is_empty));

        let mut gen_pw = Zeroizing::new(GeneratedPassword {
            id: "gen-1".into(),
            password: "generated-secret".into(),
        });
        let gen_dbg = format!("{:?}", *gen_pw);
        let gen_wrapper_dbg = format!("{gen_pw:?}");
        assert!(gen_dbg.contains("gen-1"));
        assert!(!gen_dbg.contains("generated-secret"));
        assert!(!gen_wrapper_dbg.contains("generated-secret"));
        gen_pw.zeroize();
        assert!(gen_pw.password.is_empty());
    }
}
