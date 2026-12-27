//! Concurrent model-based test (`concurrency: 2`) for `LiveDeadboltBackend` over real
//! `AF_UNIX` daemon sockets (`deadbolt-proto` + watch stream + logins + passkeys).

use deadbolt_client::Paths;
use deadbolt_proto::daemon::{
    CallerClass, CallerInfo, Change, Check, Command, ErrorCode, LoginRef, Message,
    PROTOCOL_VERSION, Reply, Request, Secret, SiteLogin, SitePasskey, SiteValues, Status,
    UnlockMethod,
};
use serde::{Deserialize, Serialize};
use slat_deadbolt::{
    DeadboltBackend, DeadboltError, LiveDeadboltBackend, PasskeyCreateParams, PasskeyGetParams,
    PasskeyVerify, VaultStatus,
};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tear_host::{
    Choice, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World, expect_eq, parallel_round,
};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

const BUG: &str = "lost-save-race";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeadboltAction {
    Unlock,
    DaemonLock,
    ListLogins,
    FillSeedLogin,
    SaveLogin { idx: u8 },
    PasskeyCreate { idx: u8, exclude_existing: bool },
    PasskeyGet,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeadboltReply {
    Unlocked,
    LockedByDaemon,
    Logins { usernames: Vec<String> },
    Filled { username: String },
    Saved { username: String },
    PasskeyCreated { cred_id: String },
    PasskeyAsserted { cred_id: String },
    ErrLocked,
    ErrExists,
    ErrOther(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeadboltSnapshot {
    pub unlocked: bool,
    pub backend_ready: bool,
    pub saved_usernames: Vec<String>,
    pub passkey_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct DeadboltOracle {
    pub expected_saved: BTreeSet<String>,
    pub expected_passkeys: BTreeSet<String>,
    pub unlocked_before_step: bool,
    pub step: usize,
    pub actions_in_step: usize,
}

struct DaemonState {
    unlocked: bool,
    saved_usernames: Vec<String>,
    passkey_ids: Vec<String>,
    watch_tx: broadcast::Sender<Change>,
    lost_save_race: bool,
}

pub struct DeadboltHarness {
    _tmp: TempDir,
    rt: Runtime,
    backend: Arc<LiveDeadboltBackend>,
    daemon: Arc<Mutex<DaemonState>>,
    server: JoinHandle<()>,
    seed_ref_str: String,
}

impl Drop for DeadboltHarness {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn make_status(unlocked: bool, data_dir: &Path) -> Status {
    Status {
        pid: std::process::id(),
        version: "0.1.0-tear".into(),
        protocol: PROTOCOL_VERSION,
        program: Some("deadbolt-tear".into()),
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
        touch_id_enabled: true,
        touch_id_ready: true,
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
            label: "slat-tear".into(),
        },
        update: None,
        telemetry_endpoint: None,
        telemetry_dropped: 0,
    }
}

impl DeadboltHarness {
    pub fn open(lost_save_race: bool) -> Result<Self, Failure> {
        let rt = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| Failure::assert("open", format!("tokio runtime: {e}")))?;
        let tmp = TempDir::new().map_err(|e| Failure::assert("open", format!("TempDir: {e}")))?;
        let dir = tmp.path();
        let sock_path = dir.join("daemon.sock");
        let paths = Paths {
            data: dir.join("data"),
            config: dir.join("config.toml"),
            socket: sock_path.clone(),
            lock: dir.join("daemon.lock"),
            log: dir.join("daemon.log"),
        };

        let seed_ref = LoginRef {
            vault: "a".repeat(64),
            item: "b".repeat(32),
        };
        let seed_ref_str = seed_ref.to_string();

        let (watch_tx, _) = broadcast::channel(32);
        let daemon = Arc::new(Mutex::new(DaemonState {
            unlocked: false,
            saved_usernames: vec!["seed".to_owned()],
            passkey_ids: Vec::new(),
            watch_tx,
            lost_save_race,
        }));

        let daemon_srv = Arc::clone(&daemon);
        let data_dir_srv = paths.data.clone();
        let listener = rt
            .block_on(async { UnixListener::bind(&sock_path) })
            .map_err(|e| Failure::assert("open", format!("bind deadbolt sock: {e}")))?;

        let server = rt.spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let shared = Arc::clone(&daemon_srv);
                let data_dir = data_dir_srv.clone();
                let seed_ref = seed_ref.clone();
                tokio::spawn(async move {
                    let (read, mut write) = stream.into_split();
                    let mut lines = BufReader::new(read).lines();
                    let Ok(Some(line)) = lines.next_line().await else {
                        return;
                    };
                    let Ok(req) = serde_json::from_str::<Request>(&line) else {
                        return;
                    };

                    if matches!(req.command, Command::Watch { .. }) {
                        let mut watch_rx = shared.lock().unwrap().watch_tx.subscribe();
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

                    // Planted race bug: read-sleep-write outside mutex on SiteSave.
                    let msg = if let Command::SiteSave { username, .. } = &req.command {
                        let (is_unlocked, race_mode, snapshot_list) = {
                            let guard = shared.lock().unwrap();
                            (
                                guard.unlocked,
                                guard.lost_save_race,
                                guard.saved_usernames.clone(),
                            )
                        };
                        if !is_unlocked {
                            Message::Error {
                                code: ErrorCode::Locked,
                                message: "vault is locked".into(),
                            }
                        } else if race_mode {
                            tokio::time::sleep(Duration::from_millis(15)).await;
                            let mut next = snapshot_list;
                            if !next.contains(username) {
                                next.push(username.clone());
                            }
                            shared.lock().unwrap().saved_usernames = next;
                            Message::Ok {
                                reply: Reply::SiteSaved {
                                    login: seed_ref.clone(),
                                    created: true,
                                },
                            }
                        } else {
                            let mut guard = shared.lock().unwrap();
                            if !guard.saved_usernames.contains(username) {
                                guard.saved_usernames.push(username.clone());
                            }
                            Message::Ok {
                                reply: Reply::SiteSaved {
                                    login: seed_ref.clone(),
                                    created: true,
                                },
                            }
                        }
                    } else {
                        let mut guard = shared.lock().unwrap();
                        match req.command {
                            Command::Status => Message::Ok {
                                reply: Reply::Status(Box::new(make_status(
                                    guard.unlocked,
                                    &data_dir,
                                ))),
                            },
                            Command::UnlockBiometric { .. } => {
                                guard.unlocked = true;
                                let _ = guard.watch_tx.send(Change::Unlocked);
                                Message::Ok { reply: Reply::Done }
                            }
                            Command::SiteLogins { .. } => {
                                if !guard.unlocked {
                                    Message::Error {
                                        code: ErrorCode::Locked,
                                        message: "vault is locked".into(),
                                    }
                                } else {
                                    let logins = guard
                                        .saved_usernames
                                        .iter()
                                        .enumerate()
                                        .map(|(i, u)| SiteLogin {
                                            login: LoginRef {
                                                vault: "a".repeat(64),
                                                item: format!("{:032x}", i + 1),
                                            },
                                            vault: "Personal".into(),
                                            title: format!("Example ({u})"),
                                            username: Some(u.clone()),
                                            has_password: true,
                                            has_otp: false,
                                            urls: vec!["https://example.com".into()],
                                            sign_in: None,
                                            recipe: None,
                                        })
                                        .collect();
                                    Message::Ok {
                                        reply: Reply::SiteLogins {
                                            site: "example.com".into(),
                                            logins,
                                        },
                                    }
                                }
                            }
                            Command::SiteFill { .. } => {
                                if !guard.unlocked {
                                    Message::Error {
                                        code: ErrorCode::Locked,
                                        message: "vault is locked".into(),
                                    }
                                } else {
                                    Message::Ok {
                                        reply: Reply::SiteFill {
                                            values: SiteValues {
                                                username: Some("seed".into()),
                                                password: Some(Secret::new("hunter2")),
                                                totp: None,
                                            },
                                        },
                                    }
                                }
                            }
                            Command::PasskeyList { rp_id, .. } => {
                                if !guard.unlocked {
                                    Message::Error {
                                        code: ErrorCode::Locked,
                                        message: "vault is locked".into(),
                                    }
                                } else {
                                    let passkeys = guard
                                        .passkey_ids
                                        .iter()
                                        .map(|cid| SitePasskey {
                                            passkey: seed_ref.clone(),
                                            vault: "Personal".into(),
                                            credential_id: cid.clone(),
                                            username: Some("alice".into()),
                                            created: Some("2026-12-26".into()),
                                        })
                                        .collect();
                                    Message::Ok {
                                        reply: Reply::Passkeys {
                                            rp_id: rp_id.unwrap_or_else(|| "example.com".into()),
                                            passkeys,
                                            can_verify: true,
                                            can_verify_passphrase: false,
                                        },
                                    }
                                }
                            }
                            Command::PasskeyCreate {
                                user_name, exclude, ..
                            } => {
                                if !guard.unlocked {
                                    Message::Error {
                                        code: ErrorCode::Locked,
                                        message: "vault is locked".into(),
                                    }
                                } else if exclude.iter().any(|e| guard.passkey_ids.contains(e)) {
                                    Message::Error {
                                        code: ErrorCode::Exists,
                                        message: "excluded credential already exists".into(),
                                    }
                                } else {
                                    let cid = format!("cred-{user_name}");
                                    if !guard.passkey_ids.contains(&cid) {
                                        guard.passkey_ids.push(cid.clone());
                                    }
                                    Message::Ok {
                                        reply: Reply::PasskeyCreated {
                                            passkey: seed_ref.clone(),
                                            credential_id: cid,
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
                            Command::PasskeyGet { .. } => {
                                if !guard.unlocked {
                                    Message::Error {
                                        code: ErrorCode::Locked,
                                        message: "vault is locked".into(),
                                    }
                                } else {
                                    let cid = guard
                                        .passkey_ids
                                        .first()
                                        .cloned()
                                        .unwrap_or_else(|| "cred-seed".to_owned());
                                    Message::Ok {
                                        reply: Reply::PasskeyAssertion {
                                            credential_id: cid,
                                            client_data_json: "eyJ0eXBlIjoid2ViYXV0aG4uZ2V0In0"
                                                .into(),
                                            authenticator_data: "AQIDBA".into(),
                                            signature: "MEUCIQ".into(),
                                            user_handle: "dXNlci0x".into(),
                                            verified: true,
                                        },
                                    }
                                }
                            }
                            _ => Message::Error {
                                code: ErrorCode::Failed,
                                message: "unsupported".into(),
                            },
                        }
                    };
                    let out = serde_json::to_string(&msg).unwrap();
                    let _ = write.write_all(format!("{out}\n").as_bytes()).await;
                });
            }
        });

        // Register a same-process peer check before `LiveDeadboltBackend::connect` so the
        // in-process fake Deadbolt daemon passes peer verification without relaxing
        // `slat-deadbolt`'s production codesign check.
        deadbolt_client::set_daemon_check(Box::new(|socket| {
            let peer =
                deadbolt_client::peer::Peer::of_server(&socket).map_err(|e| e.to_string())?;
            if peer.is_same_user() && peer.pid == std::process::id() {
                Ok(())
            } else {
                Err(format!(
                    "unexpected peer pid {} in slat-tear harness",
                    peer.pid
                ))
            }
        }));

        let backend = rt.block_on(async { LiveDeadboltBackend::connect(paths).await });
        Ok(Self {
            _tmp: tmp,
            rt,
            backend: Arc::new(backend),
            daemon,
            server,
            seed_ref_str,
        })
    }

    pub fn apply(&self, action: DeadboltAction) -> DeadboltReply {
        let backend = Arc::clone(&self.backend);
        let daemon = Arc::clone(&self.daemon);
        let seed_ref = self.seed_ref_str.clone();

        self.rt.block_on(async move {
            match action {
                DeadboltAction::Unlock => match backend.unlock().await {
                    Ok(_) => {
                        let mut rx = backend.subscribe_status();
                        let _ = tokio::time::timeout(
                            Duration::from_millis(250),
                            rx.wait_for(|s| *s == VaultStatus::Ready),
                        )
                        .await;
                        DeadboltReply::Unlocked
                    }
                    Err(e) => map_err(e),
                },
                DeadboltAction::DaemonLock => {
                    let mut rx = backend.subscribe_status();
                    {
                        let mut guard = daemon.lock().unwrap();
                        guard.unlocked = false;
                        let _ = guard.watch_tx.send(Change::Locked);
                    }
                    let _ = tokio::time::timeout(
                        Duration::from_millis(250),
                        rx.wait_for(|s| matches!(s, VaultStatus::Locked { .. })),
                    )
                    .await;
                    DeadboltReply::LockedByDaemon
                }
                DeadboltAction::ListLogins => {
                    match backend.list_logins("https://example.com").await {
                        Ok(list) => DeadboltReply::Logins {
                            usernames: list.into_iter().filter_map(|l| l.username).collect(),
                        },
                        Err(e) => map_err(e),
                    }
                }
                DeadboltAction::FillSeedLogin => {
                    match backend.fill_login("https://example.com", &seed_ref).await {
                        Ok(vals) => DeadboltReply::Filled {
                            username: vals.username.clone().unwrap_or_default(),
                        },
                        Err(e) => map_err(e),
                    }
                }
                DeadboltAction::SaveLogin { idx } => {
                    let username = format!("user-{idx}");
                    match backend
                        .save_login(
                            "https://example.com",
                            None,
                            "Example",
                            "https://example.com/login",
                            &username,
                            "s3cr3t-pass",
                        )
                        .await
                    {
                        Ok(_) => DeadboltReply::Saved { username },
                        Err(e) => map_err(e),
                    }
                }
                DeadboltAction::PasskeyCreate {
                    idx,
                    exclude_existing,
                } => {
                    let exclude = if exclude_existing {
                        daemon.lock().unwrap().passkey_ids.clone()
                    } else {
                        Vec::new()
                    };
                    let params = PasskeyCreateParams {
                        origin: "https://example.com".to_owned(),
                        rp_id: Some("example.com".to_owned()),
                        challenge: "Y2hhbGxlbmdl".to_owned(),
                        user_id: format!("uid-{idx}"),
                        user_name: format!("pk-{idx}"),
                        user_display_name: format!("PK {idx}"),
                        exclude,
                        verify: PasskeyVerify::Preferred,
                    };
                    match backend.create_passkey(params).await {
                        Ok(res) => DeadboltReply::PasskeyCreated {
                            cred_id: res.credential_id,
                        },
                        Err(e) => map_err(e),
                    }
                }
                DeadboltAction::PasskeyGet => {
                    let params = PasskeyGetParams {
                        origin: "https://example.com".to_owned(),
                        rp_id: Some("example.com".to_owned()),
                        challenge: "Y2hhbGxlbmdl".to_owned(),
                        passkey_ref: seed_ref,
                        verify: PasskeyVerify::Preferred,
                    };
                    match backend.get_passkey(params).await {
                        Ok(res) => DeadboltReply::PasskeyAsserted {
                            cred_id: res.credential_id,
                        },
                        Err(e) => map_err(e),
                    }
                }
            }
        })
    }

    pub fn snapshot(&self) -> DeadboltSnapshot {
        let guard = self.daemon.lock().unwrap();
        DeadboltSnapshot {
            unlocked: guard.unlocked,
            backend_ready: self.backend.status() == VaultStatus::Ready,
            saved_usernames: guard.saved_usernames.clone(),
            passkey_ids: guard.passkey_ids.clone(),
        }
    }
}

fn map_err(err: DeadboltError) -> DeadboltReply {
    match err {
        DeadboltError::Locked { .. } => DeadboltReply::ErrLocked,
        DeadboltError::AlreadyExists => DeadboltReply::ErrExists,
        other => DeadboltReply::ErrOther(other.to_string()),
    }
}

pub fn check_deadbolt_invariants(
    app: &DeadboltHarness,
    oracle: &DeadboltOracle,
) -> Result<(), Failure> {
    let snap = app.snapshot();

    // 1. Backend status watch stream must converge to daemon's actual lock state.
    expect_eq!("status-converges", snap.backend_ready, snap.unlocked);

    // 2. Every login that replied Saved must still be present (catches concurrent lost-save race).
    for expected in &oracle.expected_saved {
        if !snap.saved_usernames.contains(expected) {
            return Err(Failure::assert(
                "saved-logins-persist",
                format!(
                    "saved login '{expected}' was lost (daemon has {:?})",
                    snap.saved_usernames
                ),
            ));
        }
    }

    // 3. Every created passkey must still be present without duplicates.
    let unique_pks: BTreeSet<&String> = snap.passkey_ids.iter().collect();
    expect_eq!("passkeys-unique", unique_pks.len(), snap.passkey_ids.len());
    for expected in &oracle.expected_passkeys {
        if !snap.passkey_ids.contains(expected) {
            return Err(Failure::assert(
                "passkeys-persist",
                format!("created passkey '{expected}' missing from daemon"),
            ));
        }
    }

    Ok(())
}

pub struct DeadboltHost;

impl Host for DeadboltHost {
    type App = DeadboltHarness;
    type Action = DeadboltAction;
    type Reply = DeadboltReply;
    type Snap = DeadboltSnapshot;

    fn open(&self, ctx: &HostCtx) -> Result<DeadboltHarness, Failure> {
        DeadboltHarness::open(ctx.bug.as_deref() == Some(BUG))
    }

    fn act(
        &self,
        app: &mut DeadboltHarness,
        action: DeadboltAction,
        _ctx: &HostCtx,
    ) -> Result<DeadboltReply, Failure> {
        Ok(app.apply(action))
    }

    fn round(
        &self,
        app: &mut DeadboltHarness,
        actions: Vec<DeadboltAction>,
        _ctx: &HostCtx,
    ) -> Result<Vec<DeadboltReply>, Failure> {
        // Run concurrent actions on separate threads against the shared LiveDeadboltBackend.
        parallel_round(app, actions, |a, action| Ok(a.apply(action)))
    }

    fn observe(&self, app: &DeadboltHarness, _ctx: &HostCtx) -> Option<DeadboltSnapshot> {
        Some(app.snapshot())
    }
}

pub struct DeadboltPasskeyAsyncTest;

impl Test for DeadboltPasskeyAsyncTest {
    type State = DeadboltOracle;
    type Action = DeadboltAction;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: "deadbolt-passkey-async".to_owned(),
            description: Some(
                "Concurrent LiveDeadboltBackend IPC, watch stream, login saves, and WebAuthn passkeys"
                    .to_owned(),
            ),
            max_steps: Some(12),
            bug: Some(BUG.to_owned()),
            services: None,
            hosts: vec!["deadbolt".to_owned()],
            concurrency: Some(2),
            allow_pending: None,
            processes: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("deadbolt", DeadboltHost)
    }

    fn state(&self) -> DeadboltOracle {
        let mut s = DeadboltOracle::default();
        s.expected_saved.insert("seed".to_owned());
        s
    }

    fn choices(&self, w: &World<'_, DeadboltOracle>) -> Vec<Choice<DeadboltAction>> {
        let snap = w.app::<DeadboltHarness>("deadbolt").snapshot();
        let mut c = vec![
            Choice::exact(DeadboltAction::SaveLogin {
                idx: (w.step % 4) as u8,
            })
            .weight(2),
            Choice::exact(DeadboltAction::SaveLogin {
                idx: ((w.step + 1) % 4) as u8,
            })
            .weight(2),
            Choice::exact(DeadboltAction::ListLogins),
            Choice::exact(DeadboltAction::FillSeedLogin),
            Choice::exact(DeadboltAction::PasskeyCreate {
                idx: (w.step % 3) as u8,
                exclude_existing: false,
            }),
            Choice::exact(DeadboltAction::PasskeyCreate {
                idx: (w.step % 3) as u8,
                exclude_existing: true,
            }),
            Choice::exact(DeadboltAction::PasskeyGet),
        ];
        if snap.unlocked {
            c.push(Choice::exact(DeadboltAction::DaemonLock));
        } else {
            c.push(Choice::exact(DeadboltAction::Unlock).weight(3));
        }
        c
    }

    fn act(
        &self,
        w: &mut World<'_, DeadboltOracle>,
        action: DeadboltAction,
    ) -> Result<(), Failure> {
        if w.state.step != w.step {
            w.state.step = w.step;
            w.state.actions_in_step = 0;
            w.state.unlocked_before_step = w.app::<DeadboltHarness>("deadbolt").snapshot().unlocked;
        }
        w.state.actions_in_step += 1;
        w.send("deadbolt", action);
        Ok(())
    }

    fn reply(
        &self,
        w: &mut World<'_, DeadboltOracle>,
        sent: &Sent,
        reply: serde_json::Value,
    ) -> Result<(), Failure> {
        let action: DeadboltAction = serde_json::from_value(sent.action.clone())
            .map_err(|e| Failure::assert("decode-action", format!("{e}")))?;
        let reply: DeadboltReply = serde_json::from_value(reply)
            .map_err(|e| Failure::assert("decode-reply", format!("{e}")))?;

        let lone_step = w.state.actions_in_step == 1;

        match (action, &reply) {
            (DeadboltAction::FillSeedLogin | DeadboltAction::PasskeyGet, r)
                if lone_step && !w.state.unlocked_before_step =>
            {
                expect_eq!("locked-never-leaks-secrets", r, &DeadboltReply::ErrLocked);
            }
            (
                DeadboltAction::PasskeyCreate {
                    exclude_existing: true,
                    ..
                },
                r,
            ) if lone_step
                && w.state.unlocked_before_step
                && !w.state.expected_passkeys.is_empty() =>
            {
                expect_eq!("passkey-exclude-honored", r, &DeadboltReply::ErrExists);
            }
            (DeadboltAction::SaveLogin { .. }, DeadboltReply::Saved { username }) => {
                w.state.expected_saved.insert(username.clone());
            }
            (DeadboltAction::PasskeyCreate { .. }, DeadboltReply::PasskeyCreated { cred_id }) => {
                w.state.expected_passkeys.insert(cred_id.clone());
            }
            _ => {}
        }
        Ok(())
    }

    fn check(&self, w: &World<'_, DeadboltOracle>) -> Result<(), Failure> {
        check_deadbolt_invariants(w.app::<DeadboltHarness>("deadbolt"), w.state)
    }
}
