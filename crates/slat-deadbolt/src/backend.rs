//! Object-safe async backend trait for Deadbolt vault integration.

use std::future::Future;
use std::pin::Pin;

use tokio::sync::watch;
use zeroize::Zeroizing;

use crate::types::{
    DeadboltError, FillValues, GenerateRules, GeneratedPassword, LoginSummary,
    PasskeyAssertionResult, PasskeyCreateParams, PasskeyCreatedResult, PasskeyGetParams,
    PasskeyListResult, SavedLogin, SubmitCheckResult, UnlockOutcome, VaultStatus,
};

/// Boxed future returned by [`DeadboltBackend`] operations so implementations
/// can run over Tokio without blocking the Rune UI thread and remain object-safe.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Abstraction over a local Deadbolt daemon ([`crate::live::LiveDeadboltBackend`])
/// or deterministic test double ([`crate::mock::MockDeadboltBackend`]).
pub trait DeadboltBackend: Send + Sync {
    /// Returns the latest known [`VaultStatus`] without blocking.
    fn status(&self) -> VaultStatus;

    /// Subscribes to live [`VaultStatus`] transitions.
    fn subscribe_status(&self) -> watch::Receiver<VaultStatus>;

    /// Requests unlock without ever collecting vault passphrases inside Slat:
    /// uses `Command::UnlockBiometric` when `touch_id_ready == true`, else
    /// `Command::AppActivate` to bring Deadbolt's own window forward.
    fn unlock(&self) -> BoxFuture<'_, Result<UnlockOutcome, DeadboltError>>;

    /// Lists saved logins matching `origin` (without secret values).
    fn list_logins<'a>(
        &'a self,
        origin: &'a str,
    ) -> BoxFuture<'a, Result<Vec<LoginSummary>, DeadboltError>>;

    /// Fetches username, password, and current OTP code for `login_ref` on `origin`.
    fn fill_login<'a>(
        &'a self,
        origin: &'a str,
        login_ref: &'a str,
    ) -> BoxFuture<'a, Result<Zeroizing<FillValues>, DeadboltError>>;

    /// Generates a site-compliant password candidate for `origin`.
    fn generate_password<'a>(
        &'a self,
        origin: &'a str,
        field_rules: GenerateRules,
    ) -> BoxFuture<'a, Result<Zeroizing<GeneratedPassword>, DeadboltError>>;

    /// Marks a generated password candidate as kept in the page (`SiteGenerateKeep`).
    fn keep_generated_password<'a>(
        &'a self,
        origin: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, Result<(), DeadboltError>>;

    /// Drops an unused generated password candidate (`SiteGenerateDrop`).
    fn drop_generated_password<'a>(
        &'a self,
        origin: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, Result<(), DeadboltError>>;

    /// Checks a submitted login against saved Deadbolt credentials (`SiteCheck`).
    fn check_submitted<'a>(
        &'a self,
        origin: &'a str,
        username: Option<&'a str>,
        password: &'a str,
    ) -> BoxFuture<'a, Result<SubmitCheckResult, DeadboltError>>;

    /// Saves a new login or updates an existing `login_ref` in Deadbolt (`SiteSave`).
    fn save_login<'a>(
        &'a self,
        origin: &'a str,
        login_ref: Option<&'a str>,
        title: &'a str,
        url: &'a str,
        username: &'a str,
        password: &'a str,
    ) -> BoxFuture<'a, Result<SavedLogin, DeadboltError>>;

    /// Lists saved passkeys matching `origin` / `rp_id` (`PasskeyList`).
    fn list_passkeys<'a>(
        &'a self,
        origin: &'a str,
        rp_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<PasskeyListResult, DeadboltError>>;

    /// Creates and stores a new passkey in Deadbolt (`PasskeyCreate`, Touch ID verification when enabled).
    fn create_passkey<'a>(
        &'a self,
        params: PasskeyCreateParams,
    ) -> BoxFuture<'a, Result<PasskeyCreatedResult, DeadboltError>>;

    /// Signs a WebAuthn assertion using a stored passkey (`PasskeyGet`).
    fn get_passkey<'a>(
        &'a self,
        params: PasskeyGetParams,
    ) -> BoxFuture<'a, Result<PasskeyAssertionResult, DeadboltError>>;
}
