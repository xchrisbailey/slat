//! Model-based test for `RealEngineHost` + `slat-ipc` crash recovery and slat restoration
//! over real `AF_UNIX` NDJSON sockets.

use serde::{Deserialize, Serialize};
use slat_app::engine_host::{EngineBackend, EngineSpawner, RealEngineHost};
use slat_core::SlatId;
use slat_ipc::{EngineMsg, HostMsg, PROTOCOL_VERSION};
use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tear_host::{Choice, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World, expect_eq};
use tempfile::TempDir;
use tokio::runtime::Builder;
use tokio::sync::mpsc as tokio_mpsc;

const BUG: &str = "drop-restore-slat";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EngineAction {
    CreateSlat { id: u64, url_idx: u8 },
    Navigate { id: u64, url_idx: u8 },
    SetVisibility { id: u64, visible: bool },
    CloseSlat { id: u64 },
    PushMeta { id: u64, seq: u32, url_idx: u8 },
    CrashSidecar,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub connected: bool,
    pub generation: usize,
    pub peer_created_ids: Vec<u64>,
    pub last_meta_received: Option<(u64, String)>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct EngineOracle {
    pub live_slats: BTreeMap<u64, String>,
    pub crashes: usize,
    pub expected_meta: Option<(u64, String)>,
}

enum PeerControl {
    Crash,
    SendMeta {
        slat_id: SlatId,
        url: String,
        title: String,
    },
}

struct PeerState {
    generation: AtomicUsize,
    /// Per-generation log of received `HostMsg`s.
    gen_msgs: Mutex<Vec<Vec<HostMsg>>>,
    /// Per-generation in-page navigations initiated by the peer (`SendMeta`).
    gen_meta_urls: Mutex<Vec<BTreeMap<u64, String>>>,
    /// Control channel for the currently active peer generation.
    active_ctrl: Mutex<Option<tokio_mpsc::UnboundedSender<PeerControl>>>,
    /// Planted bug flag: drops one restored `CreateSlat` on crash recovery when >= 2 slats exist.
    drop_restore_bug: bool,
}

pub struct EngineIpcHarness {
    _tmp: TempDir,
    host: RealEngineHost,
    peer: Arc<PeerState>,
    last_meta: Option<(u64, String)>,
}

impl Drop for EngineIpcHarness {
    fn drop(&mut self) {
        self.host.shutdown();
    }
}

fn url_for(idx: u8) -> String {
    const URLS: [&str; 4] = [
        "https://example.com/one",
        "https://docs.rs/slat",
        "https://github.com/anomalyco/tear",
        "https://news.ycombinator.com/newest",
    ];
    URLS[(idx as usize) % URLS.len()].to_owned()
}

impl EngineIpcHarness {
    pub fn open(drop_restore_bug: bool) -> Result<Self, Failure> {
        let rt = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|e| Failure::assert("open", format!("tokio runtime: {e}")))?,
        );
        let tmp = TempDir::new().map_err(|e| Failure::assert("open", format!("TempDir: {e}")))?;
        let socket_path = tmp.path().join("slat-tear-engine.sock");
        let profile_dir = tmp.path().join("profile");
        let filter_dir = tmp.path().join("filters");

        let peer = Arc::new(PeerState {
            generation: AtomicUsize::new(0),
            gen_msgs: Mutex::new(Vec::new()),
            gen_meta_urls: Mutex::new(Vec::new()),
            active_ctrl: Mutex::new(None),
            drop_restore_bug,
        });

        let peer_spawn = Arc::clone(&peer);
        let rt_spawn = Arc::clone(&rt);

        let spawner: EngineSpawner = Arc::new(move |sock, _prof| {
            let gen_idx = peer_spawn.generation.fetch_add(1, Ordering::SeqCst);
            {
                let mut logs = peer_spawn.gen_msgs.lock().unwrap();
                while logs.len() <= gen_idx {
                    logs.push(Vec::new());
                }
            }
            {
                let mut meta_urls = peer_spawn.gen_meta_urls.lock().unwrap();
                while meta_urls.len() <= gen_idx {
                    meta_urls.push(BTreeMap::new());
                }
            }
            let (ctrl_tx, mut ctrl_rx) = tokio_mpsc::unbounded_channel::<PeerControl>();
            *peer_spawn.active_ctrl.lock().unwrap() = Some(ctrl_tx);

            let sock = sock.to_path_buf();
            let peer_task = Arc::clone(&peer_spawn);
            rt_spawn.spawn(async move {
                let Ok((mut reader, mut writer)) =
                    slat_ipc::connect::<HostMsg, EngineMsg>(&sock).await
                else {
                    return;
                };
                if writer
                    .send(&EngineMsg::Ready {
                        version: PROTOCOL_VERSION,
                    })
                    .await
                    .is_err()
                {
                    return;
                }
                loop {
                    tokio::select! {
                        biased;
                        ctrl = ctrl_rx.recv() => {
                            match ctrl {
                                Some(PeerControl::Crash) | None => break,
                                Some(PeerControl::SendMeta { slat_id, url, title }) => {
                                    if let Some(slot) = peer_task
                                        .gen_meta_urls
                                        .lock()
                                        .unwrap()
                                        .get_mut(gen_idx)
                                    {
                                        slot.insert(slat_id.0, url.clone());
                                    }
                                    let _ = writer.send(&EngineMsg::SlatMeta {
                                        slat_id,
                                        url,
                                        title,
                                        is_loading: false,
                                        can_go_back: false,
                                        can_go_forward: false,
                                    }).await;
                                }
                            }
                        }
                        incoming = reader.recv() => {
                            match incoming {
                                Ok(Some(msg)) => {
                                    let stop = matches!(msg, HostMsg::Shutdown);
                                    match &msg {
                                        HostMsg::Navigate { slat_id, .. }
                                        | HostMsg::CloseSlat { slat_id } => {
                                            if let Some(slot) = peer_task
                                                .gen_meta_urls
                                                .lock()
                                                .unwrap()
                                                .get_mut(gen_idx)
                                            {
                                                slot.remove(&slat_id.0);
                                            }
                                        }
                                        _ => {}
                                    }
                                    let mut logs = peer_task.gen_msgs.lock().unwrap();
                                    if let Some(slot) = logs.get_mut(gen_idx) {
                                        slot.push(msg);
                                    }
                                    if stop {
                                        break;
                                    }
                                }
                                _ => break,
                            }
                        }
                    }
                }
            });

            Command::new("/bin/sleep")
                .arg("30")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("spawn sleep: {e}"))
        });

        let host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            socket_path,
            profile_dir,
            filter_dir,
            spawner,
        )
        .map_err(|e| Failure::assert("open", format!("RealEngineHost::start: {e}")))?;

        let deadline = Instant::now() + Duration::from_secs(3);
        while !host.is_connected() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if !host.is_connected() {
            return Err(Failure::assert(
                "initial-connect",
                "RealEngineHost failed to connect to initial peer",
            ));
        }
        // Wait for initial Hello to land on generation 0.
        let hello_deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < hello_deadline {
            let has_hello = peer
                .gen_msgs
                .lock()
                .unwrap()
                .first()
                .is_some_and(|v| v.iter().any(|m| matches!(m, HostMsg::Hello { .. })));
            if has_hello {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        Ok(Self {
            _tmp: tmp,
            host,
            peer,
            last_meta: None,
        })
    }

    fn current_gen(&self) -> usize {
        self.peer
            .generation
            .load(Ordering::SeqCst)
            .saturating_sub(1)
    }

    fn wait_for_gen_msg_count(&self, gen_idx: usize, min_count: usize, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let len = self
                .peer
                .gen_msgs
                .lock()
                .unwrap()
                .get(gen_idx)
                .map_or(0, Vec::len);
            if len >= min_count {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn current_gen_created_map(&self) -> BTreeMap<u64, String> {
        let gen_idx = self.current_gen();
        let logs = self.peer.gen_msgs.lock().unwrap();
        let mut map = BTreeMap::new();
        if let Some(msgs) = logs.get(gen_idx) {
            for msg in msgs {
                match msg {
                    HostMsg::CreateSlat { slat_id, url, .. } => {
                        map.insert(slat_id.0, url.clone());
                    }
                    HostMsg::Navigate { slat_id, url } => {
                        if let Some(slot) = map.get_mut(&slat_id.0) {
                            *slot = url.clone();
                        }
                    }
                    HostMsg::CloseSlat { slat_id } => {
                        map.remove(&slat_id.0);
                    }
                    _ => {}
                }
            }
        }
        // Apply any in-page navigations reported by this generation's own SlatMeta events.
        if let Some(meta_urls) = self.peer.gen_meta_urls.lock().unwrap().get(gen_idx) {
            for (&id, url) in meta_urls {
                if let Some(slot) = map.get_mut(&id) {
                    *slot = url.clone();
                }
            }
        }
        if self.peer.drop_restore_bug && gen_idx > 0 && map.len() >= 2 {
            // Planted bug: drop the highest restored slat from peer state on crash recovery.
            if let Some(&last_key) = map.keys().next_back() {
                map.remove(&last_key);
            }
        }
        map
    }

    pub fn current_gen_has_hello(&self) -> bool {
        let gen_idx = self.current_gen();
        self.peer
            .gen_msgs
            .lock()
            .unwrap()
            .get(gen_idx)
            .is_some_and(|v| v.iter().any(|m| matches!(m, HostMsg::Hello { .. })))
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        let ids: Vec<u64> = self.current_gen_created_map().keys().copied().collect();
        EngineSnapshot {
            connected: self.host.is_connected(),
            generation: self.current_gen(),
            peer_created_ids: ids,
            last_meta_received: self.last_meta.clone(),
        }
    }

    pub fn apply(&mut self, action: EngineAction, expected_live: usize) -> EngineSnapshot {
        let cur_gen = self.current_gen();
        let before_len = self
            .peer
            .gen_msgs
            .lock()
            .unwrap()
            .get(cur_gen)
            .map_or(0, Vec::len);

        match action {
            EngineAction::CreateSlat { id, url_idx } => {
                self.host.send(HostMsg::CreateSlat {
                    slat_id: SlatId(id),
                    url: url_for(url_idx),
                    width_pt: 800.0,
                    height_pt: 600.0,
                    scale: 2.0,
                    container_id: None,
                });
                self.wait_for_gen_msg_count(cur_gen, before_len + 1, Duration::from_secs(2));
            }
            EngineAction::Navigate { id, url_idx } => {
                self.host.send(HostMsg::Navigate {
                    slat_id: SlatId(id),
                    url: url_for(url_idx),
                });
                self.wait_for_gen_msg_count(cur_gen, before_len + 1, Duration::from_secs(2));
            }
            EngineAction::SetVisibility { id, visible } => {
                self.host.send(HostMsg::SetVisibility {
                    slat_id: SlatId(id),
                    visible,
                    width_pt: 800.0,
                    height_pt: 600.0,
                    scale: 2.0,
                });
                self.wait_for_gen_msg_count(cur_gen, before_len + 1, Duration::from_secs(2));
            }
            EngineAction::CloseSlat { id } => {
                self.host.send(HostMsg::CloseSlat {
                    slat_id: SlatId(id),
                });
                self.wait_for_gen_msg_count(cur_gen, before_len + 1, Duration::from_secs(2));
            }
            EngineAction::PushMeta { id, seq, url_idx } => {
                let title = format!("title-{id}-{seq}");
                let url = url_for(url_idx);
                if let Some(ctrl) = self.peer.active_ctrl.lock().unwrap().as_ref() {
                    let _ = ctrl.send(PeerControl::SendMeta {
                        slat_id: SlatId(id),
                        url,
                        title: title.clone(),
                    });
                }
                let deadline = Instant::now() + Duration::from_secs(2);
                self.last_meta = None;
                while Instant::now() < deadline {
                    for ev in self.host.drain_events() {
                        if let EngineMsg::SlatMeta {
                            slat_id,
                            title: got,
                            ..
                        } = ev
                        {
                            self.last_meta = Some((slat_id.0, got));
                        }
                    }
                    if self.last_meta.is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            EngineAction::CrashSidecar => {
                let prev_gen = self.peer.generation.load(Ordering::SeqCst);
                if let Some(ctrl) = self.peer.active_ctrl.lock().unwrap().take() {
                    let _ = ctrl.send(PeerControl::Crash);
                }
                // Wait for RealEngineHost to detect EOF, respawn next generation, and replay
                // Hello + CreateSlat for every live slat.
                let deadline = Instant::now() + Duration::from_secs(5);
                while Instant::now() < deadline {
                    let g = self.peer.generation.load(Ordering::SeqCst);
                    if g > prev_gen && self.host.is_connected() {
                        let new_gen = g - 1;
                        let logs = self.peer.gen_msgs.lock().unwrap();
                        if let Some(msgs) = logs.get(new_gen) {
                            let has_hello = msgs.iter().any(|m| matches!(m, HostMsg::Hello { .. }));
                            let restored_ids: BTreeSet<u64> = msgs
                                .iter()
                                .filter_map(|m| match m {
                                    HostMsg::CreateSlat { slat_id, .. } => Some(slat_id.0),
                                    _ => None,
                                })
                                .collect();
                            if has_hello && restored_ids.len() >= expected_live {
                                break;
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                // Drain any crash-notification events emitted during recovery.
                let _ = self.host.drain_events();
            }
        }

        self.snapshot()
    }
}

pub fn check_engine_invariants(
    app: &EngineIpcHarness,
    oracle: &EngineOracle,
) -> Result<(), Failure> {
    if !app.host.is_connected() {
        return Err(Failure::assert(
            "connected",
            "RealEngineHost is not connected at quiet",
        ));
    }
    if !app.current_gen_has_hello() {
        return Err(Failure::assert(
            "hello-sent",
            format!(
                "generation {} never received HostMsg::Hello",
                app.current_gen()
            ),
        ));
    }
    expect_eq!(
        "generation-matches-crashes",
        app.current_gen(),
        oracle.crashes
    );

    let peer_map = app.current_gen_created_map();
    expect_eq!("restored-slats-match", peer_map, oracle.live_slats);

    if let Some(expected) = &oracle.expected_meta {
        expect_eq!("meta-delivered", app.last_meta.as_ref(), Some(expected));
    }
    Ok(())
}

pub struct EngineIpcHost;

impl Host for EngineIpcHost {
    type App = EngineIpcHarness;
    type Action = EngineAction;
    type Reply = EngineSnapshot;
    type Snap = EngineSnapshot;

    fn open(&self, ctx: &HostCtx) -> Result<EngineIpcHarness, Failure> {
        EngineIpcHarness::open(ctx.bug.as_deref() == Some(BUG))
    }

    fn act(
        &self,
        app: &mut EngineIpcHarness,
        action: EngineAction,
        _ctx: &HostCtx,
    ) -> Result<EngineSnapshot, Failure> {
        let expected_live = app.current_gen_created_map().len();
        Ok(app.apply(action, expected_live))
    }

    fn observe(&self, app: &EngineIpcHarness, _ctx: &HostCtx) -> Option<EngineSnapshot> {
        Some(app.snapshot())
    }
}

pub struct EngineIpcRecoveryTest;

impl Test for EngineIpcRecoveryTest {
    type State = EngineOracle;
    type Action = EngineAction;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: "engine-ipc-recovery".to_owned(),
            description: Some(
                "RealEngineHost over AF_UNIX sockets: slat lifecycle, metadata, and sidecar crash recovery"
                    .to_owned(),
            ),
            max_steps: Some(10),
            bug: Some(BUG.to_owned()),
            services: None,
            hosts: vec!["engine".to_owned()],
            concurrency: None,
            allow_pending: None,
            processes: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("engine", EngineIpcHost)
    }

    fn state(&self) -> EngineOracle {
        EngineOracle::default()
    }

    fn choices(&self, w: &World<'_, EngineOracle>) -> Vec<Choice<EngineAction>> {
        let mut c = Vec::new();
        for id in 1u64..=3 {
            if !w.state.live_slats.contains_key(&id) {
                c.push(
                    Choice::exact(EngineAction::CreateSlat {
                        id,
                        url_idx: ((w.step + id as usize) % 4) as u8,
                    })
                    .weight(2),
                );
            } else {
                c.push(Choice::exact(EngineAction::Navigate {
                    id,
                    url_idx: ((w.step + 1) % 4) as u8,
                }));
                c.push(Choice::exact(EngineAction::SetVisibility {
                    id,
                    visible: w.step.is_multiple_of(2),
                }));
                c.push(Choice::exact(EngineAction::CloseSlat { id }));
                c.push(Choice::exact(EngineAction::PushMeta {
                    id,
                    seq: w.step as u32,
                    url_idx: ((w.step + 2) % 4) as u8,
                }));
            }
        }
        // Cap crashes per trial at 2 to keep each run fast (~100ms).
        if w.state.crashes < 2 {
            c.push(Choice::exact(EngineAction::CrashSidecar).weight(2));
        }
        c
    }

    fn act(&self, w: &mut World<'_, EngineOracle>, action: EngineAction) -> Result<(), Failure> {
        w.state.expected_meta = None;
        match action {
            EngineAction::CreateSlat { id, url_idx } => {
                w.state.live_slats.insert(id, url_for(url_idx));
            }
            EngineAction::Navigate { id, url_idx } => {
                if let Some(slot) = w.state.live_slats.get_mut(&id) {
                    *slot = url_for(url_idx);
                }
            }
            EngineAction::CloseSlat { id } => {
                w.state.live_slats.remove(&id);
            }
            EngineAction::PushMeta { id, seq, url_idx } => {
                if let Some(slot) = w.state.live_slats.get_mut(&id) {
                    *slot = url_for(url_idx);
                }
                w.state.expected_meta = Some((id, format!("title-{id}-{seq}")));
            }
            EngineAction::CrashSidecar => {
                w.state.crashes += 1;
            }
            EngineAction::SetVisibility { .. } => {}
        }
        w.send("engine", action);
        Ok(())
    }

    fn reply(
        &self,
        _w: &mut World<'_, EngineOracle>,
        _sent: &Sent,
        _reply: serde_json::Value,
    ) -> Result<(), Failure> {
        Ok(())
    }

    fn check(&self, w: &World<'_, EngineOracle>) -> Result<(), Failure> {
        check_engine_invariants(w.app::<EngineIpcHarness>("engine"), w.state)
    }
}
