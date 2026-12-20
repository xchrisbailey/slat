//! Deterministic in-memory [`DeadboltBackend`] for unit tests and `slat-app --smoke`.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use tokio::sync::watch;
use zeroize::Zeroizing;

use crate::backend::{BoxFuture, DeadboltBackend};
use crate::origin::{normalize_eligible_origin, url_matches_origin, validate_eligible_url};
use crate::types::{
    DeadboltError, FillValues, GenerateRules, GeneratedPassword, LoginSummary,
    PasskeyAssertionResult, PasskeyCreateParams, PasskeyCreatedResult, PasskeyGetParams,
    PasskeyListResult, PasskeySummary, PasskeyVerify, SavedLogin, SubmitCheckResult, UnlockOutcome,
    VaultStatus,
};

/// A seeded login entry in [`MockDeadboltBackend`].
#[derive(Clone)]
pub struct MockLogin {
    pub login_ref: String,
    pub vault: String,
    pub title: String,
    pub urls: Vec<String>,
    pub username: Option<String>,
    pub password: Option<Zeroizing<String>>,
    pub otp: Option<Zeroizing<String>>,
}

impl MockLogin {
    /// Creates a new [`MockLogin`] with sensible defaults for tests.
    pub fn new(
        login_ref: impl Into<String>,
        title: impl Into<String>,
        url: impl Into<String>,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self {
            login_ref: login_ref.into(),
            vault: "Personal".into(),
            title: title.into(),
            urls: vec![url.into()],
            username: Some(username.into()),
            password: Some(Zeroizing::new(password.into())),
            otp: None,
        }
    }

    /// Attaches a current OTP code to this seeded login.
    pub fn with_otp(mut self, otp: impl Into<String>) -> Self {
        self.otp = Some(Zeroizing::new(otp.into()));
        self
    }

    fn summary(&self, origin: &str) -> LoginSummary {
        let matching_urls: Vec<String> = self
            .urls
            .iter()
            .filter(|url| url_matches_origin(url, origin))
            .cloned()
            .collect();
        LoginSummary {
            login_ref: self.login_ref.clone(),
            vault: self.vault.clone(),
            title: self.title.clone(),
            username: self.username.clone(),
            has_password: self.password.is_some(),
            has_otp: self.otp.is_some(),
            urls: matching_urls,
        }
    }
}

/// A seeded passkey entry in [`MockDeadboltBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockPasskey {
    pub passkey_ref: String,
    pub vault: String,
    pub rp_id: String,
    pub credential_id: String,
    pub user_id: String,
    pub username: Option<String>,
    pub display_name: String,
    pub created: Option<String>,
}

impl MockPasskey {
    pub fn new(
        passkey_ref: impl Into<String>,
        rp_id: impl Into<String>,
        credential_id: impl Into<String>,
        username: impl Into<String>,
    ) -> Self {
        Self {
            passkey_ref: passkey_ref.into(),
            vault: "Personal".into(),
            rp_id: rp_id.into(),
            credential_id: credential_id.into(),
            user_id: "bW9jay11c2Vy".into(),
            username: Some(username.into()),
            display_name: "Mock User".into(),
            created: Some("2026-12-20".into()),
        }
    }

    fn summary(&self) -> PasskeySummary {
        PasskeySummary {
            passkey_ref: self.passkey_ref.clone(),
            vault: self.vault.clone(),
            credential_id: self.credential_id.clone(),
            username: self.username.clone(),
            created: self.created.clone(),
        }
    }
}

/// Controls how [`MockDeadboltBackend::unlock`] behaves when locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MockUnlockBehavior {
    /// Touch ID succeeds and unlocks to [`VaultStatus::Ready`]; without Touch ID,
    /// returns [`UnlockOutcome::AppActivated`] and stays locked until `set_status(Ready)`.
    #[default]
    Succeed,
    /// Simulates user cancelling the Touch ID prompt (`DeadboltError::Cancelled`).
    Cancel,
    /// Simulates Touch ID unlocking when available, and also transitions to
    /// [`VaultStatus::Ready`] when `AppActivate` runs (useful for smoke flows).
    AutoUnlockOnAppActivate,
}

/// Recorded unlock invocation on [`MockDeadboltBackend`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockUnlockCall {
    Biometric,
    AppActivate,
}

#[derive(Clone)]
struct PendingGenerated {
    origin: String,
    password: Zeroizing<String>,
    kept: bool,
}

struct MockState {
    status: VaultStatus,
    can_verify_passkeys: bool,
    logins: Vec<MockLogin>,
    passkeys: Vec<MockPasskey>,
    pending_generated: HashMap<String, PendingGenerated>,
    ignored_origins: HashSet<String>,
    unlock_behavior: MockUnlockBehavior,
    unlock_calls: Vec<MockUnlockCall>,
    next_gen_seq: u64,
    next_login_seq: u64,
    next_passkey_seq: u64,
}

/// In-memory programmable [`DeadboltBackend`] for tests and headless smoke runs.
pub struct MockDeadboltBackend {
    state: Mutex<MockState>,
    status_tx: watch::Sender<VaultStatus>,
}

impl MockDeadboltBackend {
    /// Creates a mock backend initialized with `initial_status`.
    pub fn new(initial_status: VaultStatus) -> Self {
        let (status_tx, _) = watch::channel(initial_status);
        Self {
            state: Mutex::new(MockState {
                status: initial_status,
                can_verify_passkeys: true,
                logins: Vec::new(),
                passkeys: Vec::new(),
                pending_generated: HashMap::new(),
                ignored_origins: HashSet::new(),
                unlock_behavior: MockUnlockBehavior::default(),
                unlock_calls: Vec::new(),
                next_gen_seq: 1,
                next_login_seq: 1,
                next_passkey_seq: 1,
            }),
            status_tx,
        }
    }

    /// Creates a mock backend in [`VaultStatus::Ready`].
    pub fn ready() -> Self {
        Self::new(VaultStatus::Ready)
    }

    /// Transitions the vault status and notifies all `subscribe_status()` watchers.
    pub fn set_status(&self, status: VaultStatus) {
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.status = status;
        }
        let _ = self.status_tx.send(status);
    }

    /// Configures how `unlock()` responds when locked.
    pub fn set_unlock_behavior(&self, behavior: MockUnlockBehavior) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.unlock_behavior = behavior;
    }

    /// Seeds a login into the mock vault.
    pub fn seed_login(&self, login: MockLogin) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.logins.push(login);
    }

    /// Seeds a passkey into the mock vault.
    pub fn seed_passkey(&self, passkey: MockPasskey) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.passkeys.push(passkey);
    }

    /// Controls whether Touch ID user verification is reported as available for passkeys.
    pub fn set_can_verify(&self, can_verify: bool) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.can_verify_passkeys = can_verify;
    }

    /// Returns a snapshot of all passkeys currently stored in the mock vault.
    pub fn all_passkeys(&self) -> Vec<MockPasskey> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .passkeys
            .clone()
    }

    /// Marks `origin` as ignored for `check_submitted` (`SubmitCheckResult::Ignored`).
    pub fn ignore_origin(&self, origin: &str) -> Result<(), DeadboltError> {
        let canonical = normalize_eligible_origin(origin)?;
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.ignored_origins.insert(canonical);
        Ok(())
    }

    /// Returns recorded unlock calls (`Biometric` vs `AppActivate`).
    pub fn unlock_calls(&self) -> Vec<MockUnlockCall> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unlock_calls
            .clone()
    }

    /// Returns IDs of generated passwords currently marked as kept.
    pub fn kept_generated_ids(&self) -> Vec<String> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending_generated
            .iter()
            .filter(|(_, entry)| entry.kept)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Returns `true` if `id` is still tracked as a generated candidate.
    pub fn has_generated_candidate(&self, id: &str) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending_generated
            .contains_key(id)
    }

    /// Returns a snapshot of all logins currently stored in the mock vault.
    pub fn all_logins(&self) -> Vec<MockLogin> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .logins
            .clone()
    }
}

fn require_ready(status: VaultStatus) -> Result<(), DeadboltError> {
    match status {
        VaultStatus::Ready => Ok(()),
        VaultStatus::Locked { touch_id_ready } => Err(DeadboltError::Locked { touch_id_ready }),
        VaultStatus::NotRunning => Err(DeadboltError::NotRunning),
        VaultStatus::ProtocolMismatch { expected, found } => {
            Err(DeadboltError::ProtocolMismatch { expected, found })
        }
    }
}

fn resolve_mock_rp_id(
    canonical_origin: &str,
    rp_id: Option<&str>,
) -> Result<String, DeadboltError> {
    let origin_url =
        url::Url::parse(canonical_origin).map_err(|_| DeadboltError::DomainMismatch)?;
    let origin_host = origin_url
        .host_str()
        .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .ok_or(DeadboltError::DomainMismatch)?;
    let candidate = rp_id
        .map(|r| r.trim().trim_end_matches('.').to_ascii_lowercase())
        .filter(|r| !r.is_empty())
        .unwrap_or_else(|| origin_host.clone());
    let valid = candidate == origin_host
        || origin_host
            .strip_suffix(&candidate)
            .is_some_and(|prefix| prefix.ends_with('.'));
    if !valid {
        return Err(DeadboltError::DomainMismatch);
    }
    Ok(candidate)
}

impl DeadboltBackend for MockDeadboltBackend {
    fn status(&self) -> VaultStatus {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).status
    }

    fn subscribe_status(&self) -> watch::Receiver<VaultStatus> {
        self.status_tx.subscribe()
    }

    fn unlock(&self) -> BoxFuture<'_, Result<UnlockOutcome, DeadboltError>> {
        Box::pin(async move {
            let mut notify_ready = false;
            let outcome = {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                match guard.status {
                    VaultStatus::Ready => Ok(UnlockOutcome::Unlocked),
                    VaultStatus::NotRunning => Err(DeadboltError::NotRunning),
                    VaultStatus::ProtocolMismatch { expected, found } => {
                        Err(DeadboltError::ProtocolMismatch { expected, found })
                    }
                    VaultStatus::Locked {
                        touch_id_ready: true,
                    } => {
                        guard.unlock_calls.push(MockUnlockCall::Biometric);
                        match guard.unlock_behavior {
                            MockUnlockBehavior::Succeed
                            | MockUnlockBehavior::AutoUnlockOnAppActivate => {
                                guard.status = VaultStatus::Ready;
                                notify_ready = true;
                                Ok(UnlockOutcome::Unlocked)
                            }
                            MockUnlockBehavior::Cancel => Err(DeadboltError::Cancelled),
                        }
                    }
                    VaultStatus::Locked {
                        touch_id_ready: false,
                    } => {
                        guard.unlock_calls.push(MockUnlockCall::AppActivate);
                        if guard.unlock_behavior == MockUnlockBehavior::AutoUnlockOnAppActivate {
                            guard.status = VaultStatus::Ready;
                            notify_ready = true;
                        }
                        Ok(UnlockOutcome::AppActivated { app_running: true })
                    }
                }
            };
            if notify_ready {
                let _ = self.status_tx.send(VaultStatus::Ready);
            }
            outcome
        })
    }

    fn list_logins<'a>(
        &'a self,
        origin: &'a str,
    ) -> BoxFuture<'a, Result<Vec<LoginSummary>, DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(origin)?;
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            require_ready(guard.status)?;
            Ok(guard
                .logins
                .iter()
                .filter(|login| login.urls.iter().any(|u| url_matches_origin(u, &canonical)))
                .map(|login| login.summary(&canonical))
                .collect())
        })
    }

    fn fill_login<'a>(
        &'a self,
        origin: &'a str,
        login_ref: &'a str,
    ) -> BoxFuture<'a, Result<Zeroizing<FillValues>, DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(origin)?;
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            require_ready(guard.status)?;
            let login = guard
                .logins
                .iter()
                .find(|l| l.login_ref == login_ref)
                .ok_or(DeadboltError::NotFound)?;
            if !login.urls.iter().any(|u| url_matches_origin(u, &canonical)) {
                return Err(DeadboltError::DomainMismatch);
            }
            Ok(Zeroizing::new(FillValues {
                username: login.username.clone(),
                password: login.password.as_ref().map(|p| p.as_str().to_owned()),
                otp: login.otp.as_ref().map(|o| o.as_str().to_owned()),
            }))
        })
    }

    fn generate_password<'a>(
        &'a self,
        origin: &'a str,
        field_rules: GenerateRules,
    ) -> BoxFuture<'a, Result<Zeroizing<GeneratedPassword>, DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(origin)?;
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            require_ready(guard.status)?;
            let seq = guard.next_gen_seq;
            guard.next_gen_seq += 1;
            let min = field_rules.min_length.unwrap_or(20).max(12);
            let max = field_rules.max_length.unwrap_or(64).max(min);
            let target_len = 20.clamp(min, max);
            let mut raw = format!("MockGen!{seq:04}Aa9$XxYyZz0123456789");
            raw.truncate(target_len);
            let id = format!("mock-gen-{seq}");
            guard.pending_generated.insert(
                id.clone(),
                PendingGenerated {
                    origin: canonical,
                    password: Zeroizing::new(raw.clone()),
                    kept: false,
                },
            );
            Ok(Zeroizing::new(GeneratedPassword { id, password: raw }))
        })
    }

    fn keep_generated_password<'a>(
        &'a self,
        origin: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, Result<(), DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(origin)?;
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            require_ready(guard.status)?;
            let entry = guard
                .pending_generated
                .get_mut(id)
                .ok_or(DeadboltError::NotFound)?;
            if entry.origin != canonical {
                return Err(DeadboltError::DomainMismatch);
            }
            entry.kept = true;
            Ok(())
        })
    }

    fn drop_generated_password<'a>(
        &'a self,
        origin: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, Result<(), DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(origin)?;
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            require_ready(guard.status)?;
            if let Some(entry) = guard.pending_generated.get(id) {
                if entry.origin != canonical {
                    return Err(DeadboltError::DomainMismatch);
                }
                guard.pending_generated.remove(id);
            }
            Ok(())
        })
    }

    fn check_submitted<'a>(
        &'a self,
        origin: &'a str,
        username: Option<&'a str>,
        password: &'a str,
    ) -> BoxFuture<'a, Result<SubmitCheckResult, DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(origin)?;
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if password.is_empty() || guard.ignored_origins.contains(&canonical) {
                return Ok(SubmitCheckResult::Ignored);
            }
            require_ready(guard.status)?;
            let site_logins: Vec<&MockLogin> = guard
                .logins
                .iter()
                .filter(|login| login.urls.iter().any(|u| url_matches_origin(u, &canonical)))
                .collect();

            let matching_user: Vec<&MockLogin> = match username {
                Some(user) => site_logins
                    .into_iter()
                    .filter(|login| login.username.as_deref() == Some(user))
                    .collect(),
                None => site_logins,
            };

            if matching_user.is_empty() {
                return Ok(SubmitCheckResult::New);
            }

            if matching_user
                .iter()
                .any(|login| login.password.as_deref().map(String::as_str) == Some(password))
            {
                return Ok(SubmitCheckResult::Match);
            }

            Ok(SubmitCheckResult::Changed {
                login_ref: matching_user[0].login_ref.clone(),
            })
        })
    }

    fn save_login<'a>(
        &'a self,
        origin: &'a str,
        login_ref: Option<&'a str>,
        title: &'a str,
        url: &'a str,
        username: &'a str,
        password: &'a str,
    ) -> BoxFuture<'a, Result<SavedLogin, DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(origin)?;
            let validated_url = validate_eligible_url(url)?;
            if !url_matches_origin(&validated_url, &canonical) {
                return Err(DeadboltError::DomainMismatch);
            }
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            require_ready(guard.status)?;

            // Clear any matching pending generated password once saved.
            guard.pending_generated.retain(|_, entry| {
                entry.origin != canonical || entry.password.as_str() != password
            });

            if let Some(target_ref) = login_ref {
                let existing = guard
                    .logins
                    .iter_mut()
                    .find(|l| l.login_ref == target_ref)
                    .ok_or(DeadboltError::NotFound)?;
                if !existing
                    .urls
                    .iter()
                    .any(|u| url_matches_origin(u, &canonical))
                {
                    return Err(DeadboltError::DomainMismatch);
                }
                existing.password = Some(Zeroizing::new(password.to_owned()));
                if !username.is_empty() {
                    existing.username = Some(username.to_owned());
                }
                if !title.is_empty() {
                    existing.title = title.to_owned();
                }
                return Ok(SavedLogin {
                    login_ref: existing.login_ref.clone(),
                    created: false,
                });
            }

            let seq = guard.next_login_seq;
            guard.next_login_seq += 1;
            let new_ref = format!("{:064x}:{seq:032x}", 1u64);
            guard.logins.push(MockLogin {
                login_ref: new_ref.clone(),
                vault: "Personal".into(),
                title: title.to_owned(),
                urls: vec![validated_url],
                username: Some(username.to_owned()),
                password: Some(Zeroizing::new(password.to_owned())),
                otp: None,
            });
            Ok(SavedLogin {
                login_ref: new_ref,
                created: true,
            })
        })
    }

    fn list_passkeys<'a>(
        &'a self,
        origin: &'a str,
        rp_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<PasskeyListResult, DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(origin)?;
            let rp = resolve_mock_rp_id(&canonical, rp_id)?;
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            require_ready(guard.status)?;
            let passkeys = guard
                .passkeys
                .iter()
                .filter(|pk| pk.rp_id == rp)
                .map(MockPasskey::summary)
                .collect();
            Ok(PasskeyListResult {
                rp_id: rp,
                passkeys,
                can_verify: guard.can_verify_passkeys,
                can_verify_passphrase: !guard.can_verify_passkeys,
            })
        })
    }

    fn create_passkey<'a>(
        &'a self,
        params: PasskeyCreateParams,
    ) -> BoxFuture<'a, Result<PasskeyCreatedResult, DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(&params.origin)?;
            let rp = resolve_mock_rp_id(&canonical, params.rp_id.as_deref())?;
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            require_ready(guard.status)?;
            if params.verify == PasskeyVerify::Required && !guard.can_verify_passkeys {
                return Err(DeadboltError::Denied {
                    message: "user verification is required".into(),
                });
            }
            if guard
                .passkeys
                .iter()
                .any(|pk| pk.rp_id == rp && params.exclude.iter().any(|ex| ex == &pk.credential_id))
            {
                return Err(DeadboltError::AlreadyExists);
            }
            let seq = guard.next_passkey_seq;
            guard.next_passkey_seq += 1;
            let passkey_ref = format!("{:064x}:{seq:032x}", 2u64);
            let credential_id = format!("bW9jay1jcmVkLXt{seq}");
            guard
                .passkeys
                .retain(|pk| !(pk.rp_id == rp && pk.user_id == params.user_id));
            guard.passkeys.push(MockPasskey {
                passkey_ref: passkey_ref.clone(),
                vault: "Personal".into(),
                rp_id: rp,
                credential_id: credential_id.clone(),
                user_id: params.user_id,
                username: Some(params.user_name),
                display_name: params.user_display_name,
                created: Some("2026-12-20".into()),
            });
            let verified = params.verify != PasskeyVerify::Discouraged && guard.can_verify_passkeys;
            Ok(PasskeyCreatedResult {
                passkey_ref,
                credential_id,
                client_data_json: "eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIn0".into(),
                attestation_object: "o2NmbXRkbm9uZQ".into(),
                authenticator_data: "AQIDBA".into(),
                public_key: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE".into(),
                verified,
            })
        })
    }

    fn get_passkey<'a>(
        &'a self,
        params: PasskeyGetParams,
    ) -> BoxFuture<'a, Result<PasskeyAssertionResult, DeadboltError>> {
        Box::pin(async move {
            let canonical = normalize_eligible_origin(&params.origin)?;
            let rp = resolve_mock_rp_id(&canonical, params.rp_id.as_deref())?;
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            require_ready(guard.status)?;
            if params.verify == PasskeyVerify::Required && !guard.can_verify_passkeys {
                return Err(DeadboltError::Denied {
                    message: "user verification is required".into(),
                });
            }
            let pk = guard
                .passkeys
                .iter()
                .find(|pk| pk.passkey_ref == params.passkey_ref)
                .ok_or(DeadboltError::NotFound)?;
            if pk.rp_id != rp {
                return Err(DeadboltError::DomainMismatch);
            }
            let verified = params.verify != PasskeyVerify::Discouraged && guard.can_verify_passkeys;
            Ok(PasskeyAssertionResult {
                credential_id: pk.credential_id.clone(),
                client_data_json: "eyJ0eXBlIjoid2ViYXV0aG4uZ2V0In0".into(),
                authenticator_data: "AQIDBA".into(),
                signature: "MEUCIQ".into(),
                user_handle: pk.user_id.clone(),
                verified,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ref(n: u64) -> String {
        format!("{:064x}:{n:032x}", 0xdeadbeefu64)
    }

    #[tokio::test]
    async fn unlock_uses_biometric_when_touch_id_ready_and_app_activate_otherwise() {
        let mock = MockDeadboltBackend::new(VaultStatus::Locked {
            touch_id_ready: true,
        });
        let mut rx = mock.subscribe_status();
        assert_eq!(
            *rx.borrow(),
            VaultStatus::Locked {
                touch_id_ready: true
            }
        );

        let outcome = mock.unlock().await.unwrap();
        assert_eq!(outcome, UnlockOutcome::Unlocked);
        assert_eq!(mock.status(), VaultStatus::Ready);
        rx.changed().await.unwrap();
        assert_eq!(*rx.borrow(), VaultStatus::Ready);
        assert_eq!(mock.unlock_calls(), vec![MockUnlockCall::Biometric]);

        // Cancelled Touch ID keeps vault locked and returns Cancelled.
        mock.set_status(VaultStatus::Locked {
            touch_id_ready: true,
        });
        mock.set_unlock_behavior(MockUnlockBehavior::Cancel);
        assert_eq!(mock.unlock().await, Err(DeadboltError::Cancelled));
        assert_eq!(
            mock.status(),
            VaultStatus::Locked {
                touch_id_ready: true
            }
        );

        // Without Touch ID ready, unlock activates Deadbolt's own window.
        mock.set_unlock_behavior(MockUnlockBehavior::Succeed);
        mock.set_status(VaultStatus::Locked {
            touch_id_ready: false,
        });
        let outcome = mock.unlock().await.unwrap();
        assert_eq!(outcome, UnlockOutcome::AppActivated { app_running: true });
        assert_eq!(
            mock.unlock_calls(),
            vec![
                MockUnlockCall::Biometric,
                MockUnlockCall::Biometric,
                MockUnlockCall::AppActivate,
            ]
        );

        // NotRunning and ProtocolMismatch surface directly.
        mock.set_status(VaultStatus::NotRunning);
        assert_eq!(mock.unlock().await, Err(DeadboltError::NotRunning));

        mock.set_status(VaultStatus::ProtocolMismatch {
            expected: 14,
            found: 12,
        });
        assert_eq!(
            mock.unlock().await,
            Err(DeadboltError::ProtocolMismatch {
                expected: 14,
                found: 12
            })
        );
    }

    #[tokio::test]
    async fn end_to_end_list_fill_generate_check_and_save_flows() {
        let mock = MockDeadboltBackend::ready();
        let ref1 = sample_ref(1);
        mock.seed_login(
            MockLogin::new(
                ref1.clone(),
                "GitHub",
                "https://github.com/login",
                "octocat",
                "old-password",
            )
            .with_otp("654321"),
        );

        // Origin guard is enforced even on MockDeadboltBackend.
        assert_eq!(
            mock.list_logins("http://example.com").await,
            Err(DeadboltError::IneligibleOrigin {
                origin: "http://example.com".into()
            })
        );

        // List & fill.
        let logins = mock.list_logins("https://github.com").await.unwrap();
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].login_ref, ref1);
        assert!(logins[0].has_password);
        assert!(logins[0].has_otp);

        let filled = mock
            .fill_login("https://gist.github.com", &ref1)
            .await
            .unwrap();
        assert_eq!(filled.username.as_deref(), Some("octocat"));
        assert_eq!(filled.password.as_deref(), Some("old-password"));
        assert_eq!(filled.otp.as_deref(), Some("654321"));

        // Generate + keep / drop lifecycle.
        let gen1 = mock
            .generate_password("https://github.com", GenerateRules::default())
            .await
            .unwrap();
        assert!(mock.has_generated_candidate(&gen1.id));
        mock.keep_generated_password("https://github.com", &gen1.id)
            .await
            .unwrap();
        assert_eq!(mock.kept_generated_ids(), vec![gen1.id.clone()]);

        let gen2 = mock
            .generate_password("https://github.com", GenerateRules::default())
            .await
            .unwrap();
        mock.drop_generated_password("https://github.com", &gen2.id)
            .await
            .unwrap();
        assert!(!mock.has_generated_candidate(&gen2.id));

        // Submit check: Match, Changed, New, Ignored.
        assert_eq!(
            mock.check_submitted("https://github.com", Some("octocat"), "old-password")
                .await
                .unwrap(),
            SubmitCheckResult::Match
        );
        assert_eq!(
            mock.check_submitted("https://github.com", Some("octocat"), &gen1.password)
                .await
                .unwrap(),
            SubmitCheckResult::Changed {
                login_ref: ref1.clone()
            }
        );
        assert_eq!(
            mock.check_submitted("https://github.com", Some("newuser"), "pw-123")
                .await
                .unwrap(),
            SubmitCheckResult::New
        );
        assert_eq!(
            mock.check_submitted("https://github.com", Some("octocat"), "")
                .await
                .unwrap(),
            SubmitCheckResult::Ignored
        );

        // Save updated password -> Match on next check.
        let updated = mock
            .save_login(
                "https://github.com",
                Some(&ref1),
                "GitHub",
                "https://github.com/login",
                "octocat",
                &gen1.password,
            )
            .await
            .unwrap();
        assert_eq!(updated.login_ref, ref1);
        assert!(!updated.created);
        assert_eq!(
            mock.check_submitted("https://github.com", Some("octocat"), &gen1.password)
                .await
                .unwrap(),
            SubmitCheckResult::Match
        );

        // Save new login on local dev origin.
        let created = mock
            .save_login(
                "http://app.test:3000",
                None,
                "Local App",
                "http://app.test:3000/login",
                "dev",
                "local-pw",
            )
            .await
            .unwrap();
        assert!(created.created);
        let local_logins = mock.list_logins("http://app.test:3000").await.unwrap();
        assert_eq!(local_logins.len(), 1);
        assert_eq!(local_logins[0].login_ref, created.login_ref);
    }

    #[tokio::test]
    async fn passkey_create_list_exclude_and_get_flows() {
        let mock = MockDeadboltBackend::ready();
        let created = mock
            .create_passkey(PasskeyCreateParams {
                origin: "https://app.example.com".into(),
                rp_id: Some("example.com".into()),
                challenge: "Y2hhbGxlbmdl".into(),
                user_id: "dXNlci0x".into(),
                user_name: "octocat".into(),
                user_display_name: "The Octocat".into(),
                exclude: vec![],
                verify: PasskeyVerify::Required,
            })
            .await
            .unwrap();
        assert!(created.verified);

        let listed = mock
            .list_passkeys("https://login.example.com", Some("example.com"))
            .await
            .unwrap();
        assert_eq!(listed.rp_id, "example.com");
        assert_eq!(listed.passkeys.len(), 1);
        assert_eq!(listed.passkeys[0].credential_id, created.credential_id);

        let excluded = mock
            .create_passkey(PasskeyCreateParams {
                origin: "https://app.example.com".into(),
                rp_id: Some("example.com".into()),
                challenge: "Y2hhbGxlbmdl".into(),
                user_id: "dXNlci0y".into(),
                user_name: "other".into(),
                user_display_name: "Other".into(),
                exclude: vec![created.credential_id.clone()],
                verify: PasskeyVerify::Preferred,
            })
            .await;
        assert_eq!(excluded, Err(DeadboltError::AlreadyExists));

        let assertion = mock
            .get_passkey(PasskeyGetParams {
                origin: "https://app.example.com".into(),
                rp_id: Some("example.com".into()),
                passkey_ref: created.passkey_ref.clone(),
                challenge: "Y2hhbGxlbmdl".into(),
                verify: PasskeyVerify::Required,
            })
            .await
            .unwrap();
        assert_eq!(assertion.credential_id, created.credential_id);
        assert_eq!(assertion.user_handle, "dXNlci0x");
        assert!(assertion.verified);
    }
}
