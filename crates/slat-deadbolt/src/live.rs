//! Live Tokio-backed [`DeadboltBackend`] communicating over `daemon.sock`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use deadbolt_client::{Error as ClientError, Paths};
use deadbolt_proto::daemon::{
    Change, Command, ErrorCode, Fill, LoginRef, PROTOCOL_VERSION, PagePassword, Reply, Secret,
    SiteStatus,
};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

use crate::backend::{BoxFuture, DeadboltBackend};
use crate::origin::{normalize_eligible_origin, validate_eligible_url};
use crate::types::{
    DeadboltError, FillValues, GenerateRules, GeneratedPassword, LoginSummary,
    PasskeyAssertionResult, PasskeyCreateParams, PasskeyCreatedResult, PasskeyGetParams,
    PasskeyListResult, PasskeySummary, SavedLogin, SubmitCheckResult, UnlockOutcome, VaultStatus,
};

const RECONNECT_MIN: Duration = Duration::from_millis(250);
const RECONNECT_MAX: Duration = Duration::from_secs(5);

/// Live client connecting directly to the local Deadbolt daemon over `daemon.sock`.
///
/// Spawns a background Tokio watch task maintaining a persistent
/// `Command::Watch { app: false }` subscription and pushing [`VaultStatus`]
/// updates into a [`watch`] channel without blocking the Rune UI thread.
pub struct LiveDeadboltBackend {
    paths: Paths,
    status_tx: watch::Sender<VaultStatus>,
    status_rx: watch::Receiver<VaultStatus>,
    status_seq: Arc<StdMutex<u64>>,
    watch_task: JoinHandle<()>,
}

impl Drop for LiveDeadboltBackend {
    fn drop(&mut self) {
        self.watch_task.abort();
    }
}

impl LiveDeadboltBackend {
    /// Connects using [`deadbolt_client::Paths::get()`], probes the initial
    /// vault status, and starts the background `Command::Watch` task.
    pub async fn connect_default() -> Self {
        Self::connect(Paths::get()).await
    }

    /// Connects using explicit [`Paths`], probes the initial vault status,
    /// and starts the background `Command::Watch` task.
    pub async fn connect(paths: Paths) -> Self {
        install_daemon_check();
        let initial = probe_status(&paths).await;
        Self::start_with_initial(paths, initial)
    }

    /// Spawns the background `Command::Watch` task immediately without
    /// awaiting an initial probe (starts in [`VaultStatus::NotRunning`] until
    /// the background task completes its first probe).
    ///
    /// Must be called from within a Tokio runtime context.
    pub fn spawn_default() -> Self {
        Self::spawn(Paths::get())
    }

    /// Same as [`Self::spawn_default`], with explicit [`Paths`].
    pub fn spawn(paths: Paths) -> Self {
        install_daemon_check();
        Self::start_with_initial(paths, VaultStatus::NotRunning)
    }

    fn start_with_initial(paths: Paths, initial: VaultStatus) -> Self {
        let (status_tx, status_rx) = watch::channel(initial);
        let status_seq = Arc::new(StdMutex::new(0u64));
        let bg_paths = paths.clone();
        let bg_tx = status_tx.clone();
        let bg_seq = Arc::clone(&status_seq);
        let watch_task = tokio::spawn(watch_loop(bg_paths, bg_tx, bg_seq));
        Self {
            paths,
            status_tx,
            status_rx,
            status_seq,
            watch_task,
        }
    }

    /// Returns the [`Paths`] this backend is talking to.
    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    fn publish_status(&self, status: VaultStatus) {
        publish_status_seq(&self.status_tx, &self.status_seq, status);
    }

    async fn refresh_status(&self) -> VaultStatus {
        probe_and_publish(&self.paths, &self.status_tx, &self.status_seq).await
    }

    fn current_touch_id_ready(&self) -> bool {
        matches!(
            *self.status_rx.borrow(),
            VaultStatus::Locked {
                touch_id_ready: true
            }
        )
    }

    async fn map_error(&self, err: ClientError) -> DeadboltError {
        if let ClientError::Daemon(ref daemon) = err
            && daemon.code == ErrorCode::Version
            && let Some(id) = deadbolt_client::running(&self.paths).await
        {
            let mismatch = VaultStatus::ProtocolMismatch {
                expected: PROTOCOL_VERSION,
                found: id.protocol,
            };
            self.publish_status(mismatch);
            return DeadboltError::ProtocolMismatch {
                expected: PROTOCOL_VERSION,
                found: id.protocol,
            };
        }

        let mapped = DeadboltError::from_client_error(err, self.current_touch_id_ready());
        match mapped {
            DeadboltError::NotRunning => self.publish_status(VaultStatus::NotRunning),
            DeadboltError::ProtocolMismatch { expected, found } => {
                self.publish_status(VaultStatus::ProtocolMismatch { expected, found });
            }
            DeadboltError::Locked { .. } => {
                let refreshed = self.refresh_status().await;
                if let VaultStatus::Locked { touch_id_ready } = refreshed {
                    return DeadboltError::Locked { touch_id_ready };
                }
            }
            _ => {}
        }
        mapped
    }

    async fn activate_app(&self) -> Result<UnlockOutcome, DeadboltError> {
        match deadbolt_client::simple(&self.paths, Command::AppActivate { token: None }).await {
            Ok(Reply::Activated) => Ok(UnlockOutcome::AppActivated { app_running: true }),
            Ok(Reply::NoApp) => Ok(UnlockOutcome::AppActivated { app_running: false }),
            Ok(_) => Err(DeadboltError::UnexpectedReply {
                expected: "activated or no-app",
            }),
            Err(err) => Err(self.map_error(err).await),
        }
    }
}

fn publish_status_if_changed(tx: &watch::Sender<VaultStatus>, next: VaultStatus) {
    tx.send_if_modified(|current| {
        if *current == next {
            false
        } else {
            *current = next;
            true
        }
    });
}

fn publish_status_seq(tx: &watch::Sender<VaultStatus>, seq: &StdMutex<u64>, next: VaultStatus) {
    let mut guard = seq.lock().unwrap_or_else(|e| e.into_inner());
    *guard = guard.wrapping_add(1);
    publish_status_if_changed(tx, next);
}

/// Probes the daemon status and publishes it only if no concurrent authoritative
/// status transition occurred while the probe was in flight.
async fn probe_and_publish(
    paths: &Paths,
    tx: &watch::Sender<VaultStatus>,
    seq: &StdMutex<u64>,
) -> VaultStatus {
    for _ in 0..3 {
        let before = *seq.lock().unwrap_or_else(|e| e.into_inner());
        let probed = probe_status(paths).await;
        let mut guard = seq.lock().unwrap_or_else(|e| e.into_inner());
        if *guard == before {
            *guard = guard.wrapping_add(1);
            publish_status_if_changed(tx, probed);
            return probed;
        }
    }
    *tx.borrow()
}

async fn probe_status(paths: &Paths) -> VaultStatus {
    if let Some(status) = deadbolt_client::status(paths).await {
        return VaultStatus::from_daemon_status(&status);
    }
    if let Some(daemon) = deadbolt_client::running(paths).await
        && daemon.protocol != PROTOCOL_VERSION
    {
        return VaultStatus::ProtocolMismatch {
            expected: PROTOCOL_VERSION,
            found: daemon.protocol,
        };
    }
    VaultStatus::NotRunning
}

fn status_from_watch_error(err: &ClientError) -> Option<VaultStatus> {
    match err {
        ClientError::NewerDaemon(id) | ClientError::MismatchedDaemon(id) => {
            Some(VaultStatus::ProtocolMismatch {
                expected: PROTOCOL_VERSION,
                found: id.protocol,
            })
        }
        ClientError::Connect(..) | ClientError::Closed => Some(VaultStatus::NotRunning),
        ClientError::Daemon(daemon) if daemon.code == ErrorCode::Version => {
            Some(VaultStatus::ProtocolMismatch {
                expected: PROTOCOL_VERSION,
                found: 0,
            })
        }
        _ => None,
    }
}

async fn watch_loop(
    paths: Paths,
    status_tx: watch::Sender<VaultStatus>,
    status_seq: Arc<StdMutex<u64>>,
) {
    let mut delay = RECONNECT_MIN;

    loop {
        match deadbolt_client::watch(&paths, false).await {
            Ok(mut stream) => {
                let mut watching = false;
                loop {
                    match stream.next().await {
                        Ok(Some(Change::Watching)) => {
                            watching = true;
                            delay = RECONNECT_MIN;
                            probe_and_publish(&paths, &status_tx, &status_seq).await;
                        }
                        Ok(Some(
                            Change::Locked | Change::Unlocked | Change::Resync | Change::Vaults,
                        )) => {
                            probe_and_publish(&paths, &status_tx, &status_seq).await;
                        }
                        Ok(Some(Change::Stopping)) => {
                            publish_status_seq(&status_tx, &status_seq, VaultStatus::NotRunning);
                            break;
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => {
                            probe_and_publish(&paths, &status_tx, &status_seq).await;
                            break;
                        }
                        Err(err) => {
                            if !watching {
                                if let Some(mapped) = status_from_watch_error(&err) {
                                    if matches!(
                                        mapped,
                                        VaultStatus::ProtocolMismatch { found: 0, .. }
                                    ) {
                                        probe_and_publish(&paths, &status_tx, &status_seq).await;
                                    } else {
                                        publish_status_seq(&status_tx, &status_seq, mapped);
                                    }
                                } else {
                                    probe_and_publish(&paths, &status_tx, &status_seq).await;
                                }
                            } else {
                                probe_and_publish(&paths, &status_tx, &status_seq).await;
                            }
                            break;
                        }
                    }
                }
            }
            Err(err) => match status_from_watch_error(&err) {
                Some(VaultStatus::ProtocolMismatch { found: 0, .. }) | None => {
                    probe_and_publish(&paths, &status_tx, &status_seq).await;
                }
                Some(mapped) => {
                    publish_status_seq(&status_tx, &status_seq, mapped);
                }
            },
        }

        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(RECONNECT_MAX);
    }
}

fn install_daemon_check() {
    deadbolt_client::set_daemon_check(Box::new(|socket| {
        let peer = deadbolt_client::peer::Peer::of_server(&socket).map_err(|e| e.to_string())?;
        if !peer.is_same_user() {
            return Err(format!(
                "the Deadbolt daemon (pid {}) runs as another user",
                peer.pid
            ));
        }

        #[cfg(test)]
        if peer.pid == std::process::id() {
            return Ok(());
        }

        verify_deadbolt_peer(&socket, &peer)
    }));
}

fn verify_deadbolt_peer(
    socket: &deadbolt_client::peer::PeerHandle,
    peer: &deadbolt_client::peer::Peer,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let Some(token) = peer.token.as_ref() else {
            return Err(format!("the daemon (pid {}) has no audit token", peer.pid));
        };
        let Some(code) = deadbolt_client::peer::macos::running(token) else {
            return Err(format!("the daemon (pid {}) exited", peer.pid));
        };
        if !code.valid {
            return Err(format!(
                "the daemon (pid {}) has an invalid code signature",
                peer.pid
            ));
        }
        if code.signing_id.as_deref() == Some(deadbolt_client::peer::DAEMON_ID)
            && code.team_id.is_some()
        {
            return Ok(());
        }
        if let Some(expected) = discover_deadbolt_binary() {
            return deadbolt_client::peer::check(socket, &expected).map(|_| ());
        }
        Err("could not locate Deadbolt binary to verify daemon".into())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = peer;
        let expected = discover_deadbolt_binary()
            .ok_or_else(|| "could not locate Deadbolt binary to verify daemon".to_owned())?;
        deadbolt_client::peer::check(socket, &expected).map(|_| ())
    }
}

fn discover_deadbolt_binary() -> Option<PathBuf> {
    if let Some(override_bin) = std::env::var_os("DEADBOLT_BIN").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(override_bin);
        if path.is_file() {
            return Some(path);
        }
    }

    let mut candidates = vec![
        PathBuf::from("/Applications/Deadbolt.app/Contents/Helpers/deadbolt"),
        PathBuf::from("/opt/homebrew/bin/deadbolt"),
        PathBuf::from("/usr/local/bin/deadbolt"),
    ];
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        let home = PathBuf::from(home);
        candidates.push(home.join(".local/bin/deadbolt"));
        candidates.push(home.join(".cargo/bin/deadbolt"));
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var).filter(|p| p.is_absolute()) {
            candidates.push(dir.join("deadbolt"));
        }
    }
    candidates.into_iter().find(|path| is_executable(path))
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        std::fs::metadata(path).is_ok_and(|m| m.is_file())
    }
}

fn parse_login_ref(login_ref: &str) -> Result<LoginRef, DeadboltError> {
    login_ref
        .parse::<LoginRef>()
        .map_err(|_| DeadboltError::InvalidLoginRef {
            login_ref: login_ref.to_owned(),
        })
}

impl DeadboltBackend for LiveDeadboltBackend {
    fn status(&self) -> VaultStatus {
        *self.status_rx.borrow()
    }

    fn subscribe_status(&self) -> watch::Receiver<VaultStatus> {
        self.status_rx.clone()
    }

    fn unlock(&self) -> BoxFuture<'_, Result<UnlockOutcome, DeadboltError>> {
        Box::pin(async move {
            let status = self.refresh_status().await;
            match status {
                VaultStatus::Ready => Ok(UnlockOutcome::Unlocked),
                VaultStatus::NotRunning => Err(DeadboltError::NotRunning),
                VaultStatus::ProtocolMismatch { expected, found } => {
                    Err(DeadboltError::ProtocolMismatch { expected, found })
                }
                VaultStatus::Locked {
                    touch_id_ready: true,
                } => {
                    match deadbolt_client::simple(
                        &self.paths,
                        Command::UnlockBiometric { timeout_secs: None },
                    )
                    .await
                    {
                        Ok(Reply::Done | Reply::Unlocked { .. }) => {
                            self.publish_status(VaultStatus::Ready);
                            Ok(UnlockOutcome::Unlocked)
                        }
                        Ok(_) => Err(DeadboltError::UnexpectedReply { expected: "done" }),
                        Err(err) if err.code() == Some(ErrorCode::Cancelled) => {
                            Err(DeadboltError::Cancelled)
                        }
                        Err(_) => self.activate_app().await,
                    }
                }
                VaultStatus::Locked {
                    touch_id_ready: false,
                } => self.activate_app().await,
            }
        })
    }

    fn list_logins<'a>(
        &'a self,
        origin: &'a str,
    ) -> BoxFuture<'a, Result<Vec<LoginSummary>, DeadboltError>> {
        Box::pin(async move {
            let origin = normalize_eligible_origin(origin)?;
            match deadbolt_client::simple(&self.paths, Command::SiteLogins { origin }).await {
                Ok(Reply::SiteLogins { logins, .. }) => {
                    Ok(logins.into_iter().map(LoginSummary::from).collect())
                }
                Ok(_) => Err(DeadboltError::UnexpectedReply {
                    expected: "site-logins",
                }),
                Err(err) => Err(self.map_error(err).await),
            }
        })
    }

    fn fill_login<'a>(
        &'a self,
        origin: &'a str,
        login_ref: &'a str,
    ) -> BoxFuture<'a, Result<Zeroizing<FillValues>, DeadboltError>> {
        Box::pin(async move {
            let origin = normalize_eligible_origin(origin)?;
            let login = parse_login_ref(login_ref)?;
            match deadbolt_client::simple(
                &self.paths,
                Command::SiteFill {
                    origin,
                    login,
                    want: vec![Fill::Username, Fill::Password, Fill::Totp],
                },
            )
            .await
            {
                Ok(Reply::SiteFill { values }) => Ok(FillValues::from_site_values(values)),
                Ok(_) => Err(DeadboltError::UnexpectedReply {
                    expected: "site-fill",
                }),
                Err(err) => Err(self.map_error(err).await),
            }
        })
    }

    fn generate_password<'a>(
        &'a self,
        origin: &'a str,
        field_rules: GenerateRules,
    ) -> BoxFuture<'a, Result<Zeroizing<GeneratedPassword>, DeadboltError>> {
        Box::pin(async move {
            let origin = normalize_eligible_origin(origin)?;
            match deadbolt_client::simple(
                &self.paths,
                Command::SiteGenerate {
                    origin,
                    field: field_rules.into(),
                },
            )
            .await
            {
                Ok(Reply::SiteGenerated { password, id }) => {
                    Ok(Zeroizing::new(GeneratedPassword {
                        id,
                        password: password.expose().to_owned(),
                    }))
                }
                Ok(_) => Err(DeadboltError::UnexpectedReply {
                    expected: "site-generated",
                }),
                Err(err) => Err(self.map_error(err).await),
            }
        })
    }

    fn keep_generated_password<'a>(
        &'a self,
        origin: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, Result<(), DeadboltError>> {
        Box::pin(async move {
            let origin = normalize_eligible_origin(origin)?;
            match deadbolt_client::simple(
                &self.paths,
                Command::SiteGenerateKeep {
                    origin,
                    id: id.to_owned(),
                },
            )
            .await
            {
                Ok(Reply::Done) => Ok(()),
                Ok(_) => Err(DeadboltError::UnexpectedReply { expected: "done" }),
                Err(err) => Err(self.map_error(err).await),
            }
        })
    }

    fn drop_generated_password<'a>(
        &'a self,
        origin: &'a str,
        id: &'a str,
    ) -> BoxFuture<'a, Result<(), DeadboltError>> {
        Box::pin(async move {
            let origin = normalize_eligible_origin(origin)?;
            match deadbolt_client::simple(
                &self.paths,
                Command::SiteGenerateDrop {
                    origin,
                    id: id.to_owned(),
                },
            )
            .await
            {
                Ok(Reply::Done) => Ok(()),
                Ok(_) => Err(DeadboltError::UnexpectedReply { expected: "done" }),
                Err(err) => Err(self.map_error(err).await),
            }
        })
    }

    fn check_submitted<'a>(
        &'a self,
        origin: &'a str,
        username: Option<&'a str>,
        password: &'a str,
    ) -> BoxFuture<'a, Result<SubmitCheckResult, DeadboltError>> {
        Box::pin(async move {
            let origin = normalize_eligible_origin(origin)?;
            if password.is_empty() {
                return Ok(SubmitCheckResult::Ignored);
            }
            match deadbolt_client::simple(
                &self.paths,
                Command::SiteCheck {
                    origin,
                    username: username.map(str::to_owned),
                    password: PagePassword::Typed(Secret::new(password.to_owned())),
                },
            )
            .await
            {
                Ok(Reply::SiteCheck { status, matches }) => Ok(match status {
                    SiteStatus::Same => SubmitCheckResult::Match,
                    SiteStatus::New => SubmitCheckResult::New,
                    SiteStatus::Update => match matches.into_iter().next() {
                        Some(login) => SubmitCheckResult::Changed {
                            login_ref: login.to_string(),
                        },
                        None => SubmitCheckResult::New,
                    },
                }),
                Ok(_) => Err(DeadboltError::UnexpectedReply {
                    expected: "site-check",
                }),
                Err(err) => Err(self.map_error(err).await),
            }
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
            let origin = normalize_eligible_origin(origin)?;
            let validated_url = validate_eligible_url(url)?;
            let login = login_ref.map(parse_login_ref).transpose()?;
            match deadbolt_client::simple(
                &self.paths,
                Command::SiteSave {
                    origin,
                    login,
                    title: title.to_owned(),
                    url: validated_url,
                    username: username.to_owned(),
                    password: PagePassword::Typed(Secret::new(password.to_owned())),
                },
            )
            .await
            {
                Ok(Reply::SiteSaved { login, created }) => Ok(SavedLogin {
                    login_ref: login.to_string(),
                    created,
                }),
                Ok(_) => Err(DeadboltError::UnexpectedReply {
                    expected: "site-saved",
                }),
                Err(err) => Err(self.map_error(err).await),
            }
        })
    }

    fn list_passkeys<'a>(
        &'a self,
        origin: &'a str,
        rp_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<PasskeyListResult, DeadboltError>> {
        Box::pin(async move {
            let origin = normalize_eligible_origin(origin)?;
            let rp_id = rp_id.map(str::to_owned);
            match deadbolt_client::simple(&self.paths, Command::PasskeyList { origin, rp_id }).await
            {
                Ok(Reply::Passkeys {
                    rp_id,
                    passkeys,
                    can_verify,
                    can_verify_passphrase,
                }) => Ok(PasskeyListResult {
                    rp_id,
                    passkeys: passkeys.into_iter().map(PasskeySummary::from).collect(),
                    can_verify,
                    can_verify_passphrase,
                }),
                Ok(_) => Err(DeadboltError::UnexpectedReply {
                    expected: "passkeys",
                }),
                Err(err) => Err(self.map_error(err).await),
            }
        })
    }

    fn create_passkey<'a>(
        &'a self,
        params: PasskeyCreateParams,
    ) -> BoxFuture<'a, Result<PasskeyCreatedResult, DeadboltError>> {
        Box::pin(async move {
            let origin = normalize_eligible_origin(&params.origin)?;
            match deadbolt_client::simple(
                &self.paths,
                Command::PasskeyCreate {
                    origin,
                    rp_id: params.rp_id,
                    challenge: params.challenge,
                    user_id: params.user_id,
                    user_name: params.user_name,
                    user_display_name: params.user_display_name,
                    exclude: params.exclude,
                    verify: params.verify.into(),
                    passphrase: None,
                },
            )
            .await
            {
                Ok(Reply::PasskeyCreated {
                    passkey,
                    credential_id,
                    client_data_json,
                    attestation_object,
                    authenticator_data,
                    public_key,
                    verified,
                }) => Ok(PasskeyCreatedResult {
                    passkey_ref: passkey.to_string(),
                    credential_id,
                    client_data_json,
                    attestation_object,
                    authenticator_data,
                    public_key,
                    verified,
                }),
                Ok(_) => Err(DeadboltError::UnexpectedReply {
                    expected: "passkey-created",
                }),
                Err(err) => Err(self.map_error(err).await),
            }
        })
    }

    fn get_passkey<'a>(
        &'a self,
        params: PasskeyGetParams,
    ) -> BoxFuture<'a, Result<PasskeyAssertionResult, DeadboltError>> {
        Box::pin(async move {
            let origin = normalize_eligible_origin(&params.origin)?;
            let passkey = parse_login_ref(&params.passkey_ref)?;
            match deadbolt_client::simple(
                &self.paths,
                Command::PasskeyGet {
                    origin,
                    rp_id: params.rp_id,
                    passkey,
                    challenge: params.challenge,
                    verify: params.verify.into(),
                    passphrase: None,
                },
            )
            .await
            {
                Ok(Reply::PasskeyAssertion {
                    credential_id,
                    client_data_json,
                    authenticator_data,
                    signature,
                    user_handle,
                    verified,
                }) => Ok(PasskeyAssertionResult {
                    credential_id,
                    client_data_json,
                    authenticator_data,
                    signature,
                    user_handle,
                    verified,
                }),
                Ok(_) => Err(DeadboltError::UnexpectedReply {
                    expected: "passkey-assertion",
                }),
                Err(err) => Err(self.map_error(err).await),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use deadbolt_proto::daemon::{
        CallerClass, CallerInfo, Check, Message, Request, SiteLogin, SitePasskey, SiteValues,
        Status, UnlockMethod,
    };
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixListener;

    use super::*;

    fn test_paths(dir: &Path) -> Paths {
        Paths {
            data: dir.join("data"),
            config: dir.join("config.toml"),
            socket: dir.join("daemon.sock"),
            lock: dir.join("daemon.lock"),
            log: dir.join("daemon.log"),
        }
    }

    fn make_status(protocol: u32, unlocked: bool, touch_id_ready: bool, data_dir: &Path) -> Status {
        Status {
            pid: std::process::id(),
            version: "0.1.0".into(),
            protocol,
            program: Some("deadbolt-test".into()),
            home: data_dir.display().to_string(),
            initialized: true,
            unlocked,
            locks_in_secs: Some(600),
            unlock_timeout_secs: Some(600),
            lock_on_sleep: false,
            lock_on_screen_lock: true,
            breach_checks_enabled: false,
            clipboard_clear_secs: 30,
            auto_approve_vaults: Vec::new(),
            device: None,
            vaults: Vec::new(),
            peers_online: 0,
            peers: 0,
            touch_id_available: true,
            enclave_available: false,
            unlock_method: UnlockMethod::TouchId,
            passphrase_after_secs: None,
            touch_id_enabled: touch_id_ready,
            touch_id_ready,
            touch_id_reset: false,
            quick_unlock_ready: false,
            quick_unlock_reset: false,
            v1_store: false,
            caller: CallerInfo {
                identified: true,
                reason: None,
                class: CallerClass::Caller,
                check: Check::Signature,
                pid: std::process::id(),
                pid_version: Some(1),
                uid: None,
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

    #[derive(Clone)]
    struct FakeDaemonState {
        protocol: u32,
        unlocked: bool,
        touch_id_ready: bool,
        commands: Vec<String>,
        watch_tx: tokio::sync::broadcast::Sender<Change>,
    }

    fn spawn_fake_daemon(
        paths: &Paths,
        protocol: u32,
        unlocked: bool,
        touch_id_ready: bool,
    ) -> (Arc<Mutex<FakeDaemonState>>, JoinHandle<()>) {
        let listener = UnixListener::bind(&paths.socket).unwrap();
        let (watch_tx, _) = tokio::sync::broadcast::channel(16);
        let state = Arc::new(Mutex::new(FakeDaemonState {
            protocol,
            unlocked,
            touch_id_ready,
            commands: Vec::new(),
            watch_tx,
        }));
        let data_dir = paths.data.clone();
        let shared = Arc::clone(&state);
        let login_ref = LoginRef {
            vault: "a".repeat(64),
            item: "b".repeat(32),
        };

        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let shared = Arc::clone(&shared);
                let data_dir = data_dir.clone();
                let login_ref = login_ref.clone();
                tokio::spawn(async move {
                    let (read, mut write) = stream.into_split();
                    let mut lines = BufReader::new(read).lines();
                    let Ok(Some(line)) = lines.next_line().await else {
                        return;
                    };
                    let req: Request = serde_json::from_str(&line).unwrap();
                    let cmd_name = req.command.name().to_owned();
                    let mut watch_rx = {
                        let mut guard = shared.lock().unwrap();
                        guard.commands.push(cmd_name);
                        guard.watch_tx.subscribe()
                    };

                    if matches!(req.command, Command::Watch { .. }) {
                        let watching = serde_json::to_string(&Message::Change {
                            change: Change::Watching,
                        })
                        .unwrap();
                        if write
                            .write_all(format!("{watching}\n").as_bytes())
                            .await
                            .is_err()
                        {
                            return;
                        }
                        while let Ok(change) = watch_rx.recv().await {
                            let msg = serde_json::to_string(&Message::Change { change }).unwrap();
                            if write
                                .write_all(format!("{msg}\n").as_bytes())
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        return;
                    }

                    let msg = {
                        let mut guard = shared.lock().unwrap();
                        match req.command {
                            Command::Status => Message::Ok {
                                reply: Reply::Status(Box::new(make_status(
                                    guard.protocol,
                                    guard.unlocked,
                                    guard.touch_id_ready,
                                    &data_dir,
                                ))),
                            },
                            Command::UnlockBiometric { .. } => {
                                guard.unlocked = true;
                                let _ = guard.watch_tx.send(Change::Unlocked);
                                Message::Ok { reply: Reply::Done }
                            }
                            Command::AppActivate { .. } => Message::Ok {
                                reply: Reply::Activated,
                            },
                            Command::SiteLogins { .. } => Message::Ok {
                                reply: Reply::SiteLogins {
                                    site: "example.com".into(),
                                    logins: vec![SiteLogin {
                                        login: login_ref.clone(),
                                        vault: "Personal".into(),
                                        title: "Example".into(),
                                        username: Some("alice".into()),
                                        has_password: true,
                                        has_otp: true,
                                        urls: vec!["https://example.com".into()],
                                        sign_in: None,
                                        recipe: None,
                                    }],
                                },
                            },
                            Command::SiteFill { .. } => Message::Ok {
                                reply: Reply::SiteFill {
                                    values: SiteValues {
                                        username: Some("alice".into()),
                                        password: Some(Secret::new("hunter2")),
                                        totp: Some(Secret::new("123456")),
                                    },
                                },
                            },
                            Command::SiteGenerate { .. } => Message::Ok {
                                reply: Reply::SiteGenerated {
                                    password: Secret::new("GenPass!1234567890"),
                                    id: "cand-1".into(),
                                },
                            },
                            Command::SiteGenerateKeep { .. } | Command::SiteGenerateDrop { .. } => {
                                Message::Ok { reply: Reply::Done }
                            }
                            Command::SiteCheck { .. } => Message::Ok {
                                reply: Reply::SiteCheck {
                                    status: SiteStatus::Update,
                                    matches: vec![login_ref.clone()],
                                },
                            },
                            Command::SiteSave { .. } => Message::Ok {
                                reply: Reply::SiteSaved {
                                    login: login_ref.clone(),
                                    created: false,
                                },
                            },
                            Command::PasskeyList { rp_id, .. } => Message::Ok {
                                reply: Reply::Passkeys {
                                    rp_id: rp_id.unwrap_or_else(|| "example.com".into()),
                                    passkeys: vec![SitePasskey {
                                        passkey: login_ref.clone(),
                                        vault: "Personal".into(),
                                        credential_id: "cred-1".into(),
                                        username: Some("alice".into()),
                                        created: Some("2026-12-20".into()),
                                    }],
                                    can_verify: true,
                                    can_verify_passphrase: false,
                                },
                            },
                            Command::PasskeyCreate { exclude, .. } => {
                                if exclude.iter().any(|id| id == "cred-dup") {
                                    Message::Error {
                                        code: ErrorCode::Exists,
                                        message: "passkey already excluded".into(),
                                    }
                                } else {
                                    Message::Ok {
                                        reply: Reply::PasskeyCreated {
                                            passkey: login_ref.clone(),
                                            credential_id: "cred-new".into(),
                                            client_data_json: "eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIn0"
                                                .into(),
                                            attestation_object: "o2NmbXRkbm9uZQ".into(),
                                            authenticator_data: "AQIDBA".into(),
                                            public_key: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE"
                                                .into(),
                                            verified: true,
                                        },
                                    }
                                }
                            }
                            Command::PasskeyGet { .. } => Message::Ok {
                                reply: Reply::PasskeyAssertion {
                                    credential_id: "cred-1".into(),
                                    client_data_json: "eyJ0eXBlIjoid2ViYXV0aG4uZ2V0In0".into(),
                                    authenticator_data: "AQIDBA".into(),
                                    signature: "MEUCIQ".into(),
                                    user_handle: "dXNlci0x".into(),
                                    verified: true,
                                },
                            },
                            _ => Message::Error {
                                code: ErrorCode::Failed,
                                message: "unsupported in fake".into(),
                            },
                        }
                    };
                    let out = serde_json::to_string(&msg).unwrap();
                    let _ = write.write_all(format!("{out}\n").as_bytes()).await;
                });
            }
        });

        (state, task)
    }

    #[tokio::test]
    async fn live_backend_reports_not_running_when_socket_absent() {
        let dir = tempfile::tempdir().unwrap();
        let backend = LiveDeadboltBackend::connect(test_paths(dir.path())).await;
        assert_eq!(backend.status(), VaultStatus::NotRunning);
        assert_eq!(
            backend.list_logins("https://example.com").await,
            Err(DeadboltError::NotRunning)
        );
    }

    #[tokio::test]
    async fn live_backend_detects_protocol_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let (_state, server) = spawn_fake_daemon(&paths, PROTOCOL_VERSION + 2, true, false);
        let backend = LiveDeadboltBackend::connect(paths).await;
        assert_eq!(
            backend.status(),
            VaultStatus::ProtocolMismatch {
                expected: PROTOCOL_VERSION,
                found: PROTOCOL_VERSION + 2,
            }
        );
        server.abort();
    }

    #[tokio::test]
    async fn live_backend_watch_stream_unlock_and_autofill_flow() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let (state, server) = spawn_fake_daemon(&paths, PROTOCOL_VERSION, false, true);
        let backend = LiveDeadboltBackend::connect(paths).await;
        let mut rx = backend.subscribe_status();
        assert_eq!(
            backend.status(),
            VaultStatus::Locked {
                touch_id_ready: true
            }
        );

        // Unlock with touch_id_ready == true invokes UnlockBiometric.
        let outcome = backend.unlock().await.unwrap();
        assert_eq!(outcome, UnlockOutcome::Unlocked);
        assert_eq!(backend.status(), VaultStatus::Ready);
        rx.wait_for(|s| *s == VaultStatus::Ready).await.unwrap();

        // Watch stream observes Lock/Stopping transitions too.
        {
            let mut guard = state.lock().unwrap();
            guard.unlocked = false;
            guard.touch_id_ready = false;
            let _ = guard.watch_tx.send(Change::Locked);
        }
        rx.wait_for(|s| {
            *s == VaultStatus::Locked {
                touch_id_ready: false,
            }
        })
        .await
        .unwrap();

        // Unlock without touch_id_ready invokes AppActivate.
        let outcome = backend.unlock().await.unwrap();
        assert_eq!(outcome, UnlockOutcome::AppActivated { app_running: true });

        // List, fill, generate+keep/drop, check_submitted, save_login.
        let logins = backend.list_logins("https://example.com").await.unwrap();
        assert_eq!(logins.len(), 1);
        let login_ref = &logins[0].login_ref;

        let filled = backend
            .fill_login("https://example.com", login_ref)
            .await
            .unwrap();
        assert_eq!(filled.username.as_deref(), Some("alice"));
        assert_eq!(filled.password.as_deref(), Some("hunter2"));
        assert_eq!(filled.otp.as_deref(), Some("123456"));

        let gen_pw = backend
            .generate_password("https://example.com", GenerateRules::default())
            .await
            .unwrap();
        assert_eq!(gen_pw.id, "cand-1");
        backend
            .keep_generated_password("https://example.com", &gen_pw.id)
            .await
            .unwrap();
        backend
            .drop_generated_password("https://example.com", &gen_pw.id)
            .await
            .unwrap();

        let check = backend
            .check_submitted("https://example.com", Some("alice"), "new-pw")
            .await
            .unwrap();
        assert_eq!(
            check,
            SubmitCheckResult::Changed {
                login_ref: login_ref.clone()
            }
        );

        let saved = backend
            .save_login(
                "https://example.com",
                Some(login_ref),
                "Example",
                "https://example.com/login",
                "alice",
                "new-pw",
            )
            .await
            .unwrap();
        assert_eq!(saved.login_ref, *login_ref);
        assert!(!saved.created);

        let commands = state.lock().unwrap().commands.clone();
        assert!(commands.contains(&"unlock-biometric".to_owned()));
        assert!(commands.contains(&"app-activate".to_owned()));
        assert!(commands.contains(&"site-logins".to_owned()));
        assert!(commands.contains(&"site-fill".to_owned()));
        assert!(commands.contains(&"site-generate".to_owned()));
        assert!(commands.contains(&"site-generate-keep".to_owned()));
        assert!(commands.contains(&"site-generate-drop".to_owned()));
        assert!(commands.contains(&"site-check".to_owned()));
        assert!(commands.contains(&"site-save".to_owned()));

        server.abort();
    }

    #[tokio::test]
    async fn live_backend_passkey_list_create_and_get_flow() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let (state, server) = spawn_fake_daemon(&paths, PROTOCOL_VERSION, true, true);
        let backend = LiveDeadboltBackend::connect(paths).await;

        let list = backend
            .list_passkeys("https://example.com", Some("example.com"))
            .await
            .unwrap();
        assert_eq!(list.rp_id, "example.com");
        assert!(list.can_verify);
        assert_eq!(list.passkeys.len(), 1);
        let pk_ref = list.passkeys[0].passkey_ref.clone();

        let created = backend
            .create_passkey(crate::PasskeyCreateParams {
                origin: "https://example.com".into(),
                rp_id: Some("example.com".into()),
                challenge: "Y2hhbGxlbmdl".into(),
                user_id: "dXNlci0x".into(),
                user_name: "alice".into(),
                user_display_name: "Alice".into(),
                exclude: vec![],
                verify: crate::PasskeyVerify::Required,
            })
            .await
            .unwrap();
        assert_eq!(created.credential_id, "cred-new");
        assert!(created.verified);

        let dup = backend
            .create_passkey(crate::PasskeyCreateParams {
                origin: "https://example.com".into(),
                rp_id: Some("example.com".into()),
                challenge: "Y2hhbGxlbmdl".into(),
                user_id: "dXNlci0x".into(),
                user_name: "alice".into(),
                user_display_name: "Alice".into(),
                exclude: vec!["cred-dup".into()],
                verify: crate::PasskeyVerify::Preferred,
            })
            .await;
        assert_eq!(dup, Err(DeadboltError::AlreadyExists));

        let assertion = backend
            .get_passkey(crate::PasskeyGetParams {
                origin: "https://example.com".into(),
                rp_id: Some("example.com".into()),
                passkey_ref: pk_ref,
                challenge: "Y2hhbGxlbmdl".into(),
                verify: crate::PasskeyVerify::Required,
            })
            .await
            .unwrap();
        assert_eq!(assertion.credential_id, "cred-1");
        assert_eq!(assertion.user_handle, "dXNlci0x");
        assert!(assertion.verified);

        let commands = state.lock().unwrap().commands.clone();
        assert!(commands.contains(&"passkey-list".to_owned()));
        assert!(commands.contains(&"passkey-create".to_owned()));
        assert!(commands.contains(&"passkey-get".to_owned()));

        server.abort();
    }
}
