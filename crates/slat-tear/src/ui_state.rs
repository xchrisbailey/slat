//! Model-based test for `SlatApp`'s overlay, `InputMode`, Space/Slat, and async engine event
//! state machine inside a real headless `rune::Runtime<SlatApp>`.

use rune::{App, Env, Key, KeyEvent, Mods, Runtime};
use serde::{Deserialize, Serialize};
use slat_app::engine_host::MockEngineHost;
use slat_app::state::{
    OmnibarMode, SIDEBAR_WIDTH_COLLAPSED, SIDEBAR_WIDTH_EXPANDED, SPACE_RAIL_HEIGHT, SlatApp,
    app_spec,
};
use slat_app::views::library_panel::LibraryTab;
use slat_core::{
    Action, Config, HintTarget, InputMode, RailPosition, SlatId, SpaceContainer, Store, ThemeMode,
    ThemePreset,
};
use slat_deadbolt::{DeadboltBackend, MockDeadboltBackend, MockLogin, VaultStatus};
use slat_ipc::{ContextMenuContext, EngineMsg};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use tear_host::{Choice, Failure, Host, HostCtx, Hosts, Sent, Test, TestInfo, World, expect_eq};
use tempfile::TempDir;
use tokio::runtime::Builder;

const BUG: &str = "stale-modal-mode";
const VIEWPORT_W: f32 = 1280.0;
const VIEWPORT_H: f32 = 800.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiAction {
    OpenSlat { url_idx: u8 },
    CloseFocusedSlat,
    CreateSpace { name_idx: u8 },
    SwitchSpace { idx: u8 },
    DeleteActiveSpace,
    ToggleLayoutMode,
    ToggleOverview,
    SwitchThemePreset { preset_idx: u8 },
    SwitchThemeMode { mode_idx: u8 },
    SwitchRailPosition { left: bool },
    ToggleSidebarCollapsed,
    OpenOmnibar,
    OpenFind,
    OpenSettings,
    OpenSpaceManager,
    OpenDownloads,
    OpenLibrary,
    OpenHelp,
    OpenContextMenu,
    OpenDeadboltPicker,
    EnterHintMode,
    PressEscape,
    EngineSlatCrashed,
    EnginePasskeyPrompt,
    EngineDownloadStarted,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSnapshot {
    pub input_mode: String,
    pub theme_preset: String,
    pub rail_position: String,
    pub sidebar_collapsed: bool,
    pub space_count: usize,
    pub active_slat_count: usize,
    pub open_overlays: Vec<String>,
    pub overflow_count: usize,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct UiOracleState {
    pub steps: usize,
}

/// Pure data summary inspected on the host side after each headless Rune step.
#[derive(Clone, Debug)]
struct UiInspection {
    snapshot: UiSnapshot,
    invariant_violation: Option<(String, String)>,
}

enum WorkerCmd {
    Apply {
        action: UiAction,
        reply: mpsc::Sender<UiInspection>,
    },
    Shutdown,
}

/// Send-safe handle driving a real headless `rune::Runtime<SlatApp>` on its own UI thread.
pub struct UiAppHarness {
    tx: mpsc::Sender<WorkerCmd>,
    worker: Option<JoinHandle<()>>,
    last: UiInspection,
}

impl Drop for UiAppHarness {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerCmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

struct InnerUi {
    _tmp: TempDir,
    rt: Runtime<SlatApp>,
    incoming: Arc<Mutex<VecDeque<EngineMsg>>>,
    next_request_id: u64,
    next_download_id: u64,
    stale_modal_bug: bool,
}

impl InnerUi {
    fn open(stale_modal_bug: bool) -> Result<Self, String> {
        let rt_tokio = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .map_err(|e| format!("tokio runtime: {e}"))?,
        );
        let tmp = TempDir::new().map_err(|e| format!("TempDir: {e}"))?;
        let db_path = tmp.path().join("slat-tear-ui.db");
        let store = Store::open(&db_path).map_err(|e| format!("Store: {e}"))?;

        let engine = MockEngineHost::new();
        let incoming = engine.incoming_handle();

        let mock_deadbolt = Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
        mock_deadbolt.seed_login(MockLogin::new(
            "personal:example",
            "Example",
            "https://example.com/login",
            "alice",
            "hunter2",
        ));
        let deadbolt: Arc<dyn DeadboltBackend> = mock_deadbolt;

        let app_state = SlatApp::with_backends(
            rt_tokio,
            Config::default(),
            store,
            Box::new(engine),
            deadbolt,
        );
        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app_state)
            .headless_runtime((VIEWPORT_W, VIEWPORT_H), Env::new(true, 2.0));
        rt.frame(1.0 / 60.0);

        Ok(Self {
            _tmp: tmp,
            rt,
            incoming,
            next_request_id: 1,
            next_download_id: 1,
            stale_modal_bug,
        })
    }

    fn open_overlays(&self) -> Vec<String> {
        let s = &self.rt.state;
        let mut out = Vec::new();
        if s.omnibar.open {
            out.push("omnibar".to_owned());
        }
        if s.find_bar.open {
            out.push("find".to_owned());
        }
        if s.overview.open {
            out.push("overview".to_owned());
        }
        if s.hint_session.is_some() {
            out.push("hint".to_owned());
        }
        if s.deadbolt_picker.open {
            out.push("deadbolt_picker".to_owned());
        }
        if s.passkey_prompt.open {
            out.push("passkey_prompt".to_owned());
        }
        if s.help_open {
            out.push("help".to_owned());
        }
        if s.settings.open {
            out.push("settings".to_owned());
        }
        if s.space_manager.open {
            out.push("space_manager".to_owned());
        }
        if s.context_menu.open {
            out.push("context_menu".to_owned());
        }
        if s.downloads_open {
            out.push("downloads".to_owned());
        }
        if s.library.open {
            out.push("library".to_owned());
        }
        out
    }

    fn inspect(&self) -> UiInspection {
        let s = &self.rt.state;
        let overlays = self.open_overlays();
        let warnings = self.rt.overflow_warnings();
        let snapshot = UiSnapshot {
            input_mode: format!("{:?}", s.input_mode),
            theme_preset: format!("{:?}", s.config.theme_preset),
            rail_position: format!("{:?}", s.config.rail_position),
            sidebar_collapsed: s.config.sidebar_collapsed,
            space_count: s.workspace.spaces.len(),
            active_slat_count: s.workspace.active_space().slats.len(),
            open_overlays: overlays.clone(),
            overflow_count: warnings.len(),
        };

        let violation = check_inner_invariants(s, &overlays, &warnings);
        UiInspection {
            snapshot,
            invariant_violation: violation,
        }
    }

    fn apply(&mut self, action: UiAction) -> UiInspection {
        const URLS: [&str; 4] = [
            "https://example.com/a",
            "https://docs.rs/slat",
            "https://github.com/anomalyco/tear",
            "https://news.ycombinator.com/item?id=1",
        ];
        const NAMES: [&str; 3] = ["Research", "Work", "Reading"];

        let was_settings = self.rt.state.settings.open;
        let is_escape = matches!(action, UiAction::PressEscape);
        match action {
            UiAction::OpenSlat { url_idx } => {
                let url = URLS[(url_idx as usize) % URLS.len()];
                self.rt.update(|app, _| {
                    app.open_slat(url);
                });
            }
            UiAction::CloseFocusedSlat => {
                self.rt.update(|app, _| {
                    if let Some(id) = app.workspace.active_space().focused_slat {
                        app.close_slat_by_id(id);
                    }
                });
            }
            UiAction::CreateSpace { name_idx } => {
                let name = NAMES[(name_idx as usize) % NAMES.len()];
                self.rt.update(|app, _| {
                    if app.workspace.spaces.len() < 4 {
                        app.create_space_with_container(name, SpaceContainer::Shared);
                    }
                });
            }
            UiAction::SwitchSpace { idx } => {
                self.rt.update(|app, _| {
                    let n = app.workspace.spaces.len();
                    if n > 0 {
                        let id = app.workspace.spaces[(idx as usize) % n].id;
                        app.switch_space_id(id);
                    }
                });
            }
            UiAction::DeleteActiveSpace => {
                self.rt.update(|app, _| {
                    if app.workspace.spaces.len() > 1 {
                        let id = app.workspace.active_space;
                        app.delete_space_by_id(id);
                    }
                });
            }
            UiAction::ToggleLayoutMode => {
                self.rt.update(|app, _| {
                    app.dispatch_action(Action::ToggleLayoutMode);
                });
            }
            UiAction::ToggleOverview => {
                self.rt.update(|app, _| {
                    app.toggle_overview();
                });
            }
            UiAction::SwitchThemePreset { preset_idx } => {
                let preset = ThemePreset::ALL[(preset_idx as usize) % ThemePreset::ALL.len()];
                self.rt.update(|app, tx| {
                    app.set_theme_preset(preset, Some(tx));
                });
            }
            UiAction::SwitchThemeMode { mode_idx } => {
                const MODES: [ThemeMode; 3] =
                    [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];
                let mode = MODES[(mode_idx as usize) % MODES.len()];
                self.rt.update(|app, _| {
                    app.set_theme_mode(mode);
                });
            }
            UiAction::SwitchRailPosition { left } => {
                let pos = if left {
                    RailPosition::Left
                } else {
                    RailPosition::Top
                };
                self.rt.update(|app, _| {
                    app.set_rail_position(pos);
                });
            }
            UiAction::ToggleSidebarCollapsed => {
                self.rt.update(|app, _| {
                    app.dispatch_action(Action::ToggleSidebar);
                });
            }
            UiAction::OpenOmnibar => {
                self.rt.update(|app, _| {
                    app.open_omnibar(OmnibarMode::NavigateCurrent, "");
                });
            }
            UiAction::OpenFind => {
                self.rt.update(|app, _| {
                    app.dispatch_action(Action::OpenFind);
                });
            }
            UiAction::OpenSettings => {
                self.rt.update(|app, _| {
                    app.open_settings();
                });
            }
            UiAction::OpenSpaceManager => {
                self.rt.update(|app, _| {
                    app.open_space_manager(None);
                });
            }
            UiAction::OpenDownloads => {
                self.rt.update(|app, _| {
                    app.open_downloads_panel();
                });
            }
            UiAction::OpenLibrary => {
                self.rt.update(|app, _| {
                    app.open_library(LibraryTab::Bookmarks);
                });
            }
            UiAction::OpenHelp => {
                self.rt.update(|app, _| {
                    app.open_help();
                });
            }
            UiAction::OpenContextMenu => {
                self.rt.update(|app, _| {
                    let slat_id = app
                        .workspace
                        .active_space()
                        .focused_slat
                        .unwrap_or(SlatId(1));
                    app.open_context_menu(ContextMenuContext {
                        slat_id,
                        x: 240.0,
                        y: 180.0,
                        link_url: Some("https://example.com/link".to_owned()),
                        src_url: None,
                        has_image: false,
                        selection_text: Some("slat".to_owned()),
                        is_editable: false,
                        page_url: Some("https://example.com".to_owned()),
                        frame_url: Some("https://example.com".to_owned()),
                        can_go_back: true,
                        can_go_forward: false,
                    });
                });
            }
            UiAction::OpenDeadboltPicker => {
                self.rt.update(|app, _| {
                    app.open_deadbolt_picker();
                });
            }
            UiAction::EnterHintMode => {
                let slat_id = self
                    .rt
                    .state
                    .workspace
                    .active_space()
                    .focused_slat
                    .unwrap_or(SlatId(1));
                self.rt.update(|app, _| {
                    app.dispatch_action(Action::EnterHintMode { new_slat: false });
                });
                {
                    let mut q = self.incoming.lock().unwrap();
                    q.push_back(EngineMsg::HintsScanned {
                        slat_id,
                        hints: vec![
                            HintTarget {
                                id: 1,
                                x: 40.0,
                                y: 40.0,
                                width: 80.0,
                                height: 24.0,
                                tag: "a".to_owned(),
                            },
                            HintTarget {
                                id: 2,
                                x: 160.0,
                                y: 40.0,
                                width: 80.0,
                                height: 24.0,
                                tag: "button".to_owned(),
                            },
                        ],
                    });
                }
                self.rt.update(|app, _| {
                    app.drain_engine_events();
                });
            }
            UiAction::PressEscape => {
                self.rt.key(KeyEvent {
                    key: Key::Escape,
                    mods: Mods::NONE,
                });
            }
            UiAction::EngineSlatCrashed => {
                if let Some(slat_id) = self.rt.state.workspace.active_space().focused_slat {
                    self.incoming
                        .lock()
                        .unwrap()
                        .push_back(EngineMsg::SlatCrashed { slat_id });
                    self.rt.update(|app, _| {
                        app.drain_engine_events();
                    });
                }
            }
            UiAction::EnginePasskeyPrompt => {
                if let Some(slat_id) = self.rt.state.workspace.active_space().focused_slat {
                    let req_id = self.next_request_id;
                    self.next_request_id += 1;
                    self.incoming
                        .lock()
                        .unwrap()
                        .push_back(EngineMsg::PasskeyGetRequested {
                            slat_id,
                            request_id: req_id,
                            origin: "https://example.com".to_owned(),
                            rp_id: Some("example.com".to_owned()),
                            challenge: "Y2hhbGxlbmdl".to_owned(),
                            allow: None,
                            user_verification: Some("preferred".to_owned()),
                            mediation: None,
                            has_unsupported_extensions: false,
                        });
                    self.rt.update(|app, _| {
                        app.drain_engine_events();
                    });
                }
            }
            UiAction::EngineDownloadStarted => {
                let dl_id = self.next_download_id;
                self.next_download_id += 1;
                {
                    let mut q = self.incoming.lock().unwrap();
                    q.push_back(EngineMsg::DownloadStarted {
                        download_id: dl_id,
                        url: "https://example.com/file.zip".to_owned(),
                        filename: format!("file-{dl_id}.zip"),
                        total_bytes: Some(1024),
                    });
                    q.push_back(EngineMsg::DownloadDone {
                        download_id: dl_id,
                        path: PathBuf::from(format!("/tmp/file-{dl_id}.zip")),
                        success: true,
                        error: None,
                    });
                }
                self.rt.update(|app, _| {
                    app.drain_engine_events();
                });
            }
        }

        self.rt.frame(1.0 / 60.0);
        if self.stale_modal_bug && is_escape && was_settings && !self.rt.state.settings.open {
            // Planted bug: leave InputMode stuck in Settings after Escape closes the panel.
            self.rt.state.input_mode = InputMode::Settings;
        }
        self.inspect()
    }
}

fn check_inner_invariants<W: std::fmt::Debug>(
    s: &SlatApp,
    overlays: &[String],
    warnings: &[W],
) -> Option<(String, String)> {
    // 1. Active space must always exist and workspace must never become empty.
    if s.workspace.spaces.is_empty() {
        return Some((
            "non-empty-spaces".to_owned(),
            "workspace.spaces became empty".to_owned(),
        ));
    }
    if !s
        .workspace
        .spaces
        .iter()
        .any(|sp| sp.id == s.workspace.active_space)
    {
        return Some((
            "active-space-exists".to_owned(),
            format!(
                "active_space {:?} missing from spaces",
                s.workspace.active_space
            ),
        ));
    }

    // 2. Every space's focused_slat must point to an existing slat (or None iff empty).
    for sp in &s.workspace.spaces {
        if sp.slats.is_empty() {
            if sp.focused_slat.is_some() {
                return Some((
                    "empty-space-no-focus".to_owned(),
                    format!(
                        "space {:?} has no slats but focused_slat = {:?}",
                        sp.id, sp.focused_slat
                    ),
                ));
            }
        } else {
            let Some(fid) = sp.focused_slat else {
                return Some((
                    "non-empty-space-has-focus".to_owned(),
                    format!(
                        "space {:?} has {} slats but focused_slat is None",
                        sp.id,
                        sp.slats.len()
                    ),
                ));
            };
            if !sp.slats.iter().any(|sl| sl.id == fid) {
                return Some((
                    "focused-slat-exists".to_owned(),
                    format!("focused_slat {:?} missing from space {:?}", fid, sp.id),
                ));
            }
        }
    }

    // 3. Overlay mutual exclusion: at most one exclusive modal/overlay open at once.
    if overlays.len() > 1 {
        return Some((
            "overlay-mutual-exclusion".to_owned(),
            format!(
                "multiple overlays open simultaneously: {:?} (input_mode={:?})",
                overlays, s.input_mode
            ),
        ));
    }

    // 4. InputMode must match whichever overlay is open (or Normal/WebInput/PassThrough when none).
    let expected_mode = match overlays.first().map(String::as_str) {
        Some("omnibar") => Some(InputMode::Omnibar),
        Some("find") => Some(InputMode::Find),
        Some("overview") => Some(InputMode::Overview),
        Some("hint") => Some(InputMode::Hint),
        Some("deadbolt_picker") => Some(InputMode::DeadboltPicker),
        Some("passkey_prompt") => Some(InputMode::PasskeyPrompt),
        Some("help") => Some(InputMode::Help),
        Some("settings") => Some(InputMode::Settings),
        Some("space_manager") => Some(InputMode::SpaceManager),
        Some("context_menu") => Some(InputMode::ContextMenu),
        Some("downloads") => Some(InputMode::Downloads),
        Some("library") => Some(InputMode::Library),
        _ => None,
    };

    if let Some(expected) = expected_mode {
        if s.input_mode != expected {
            return Some((
                "input-mode-matches-overlay".to_owned(),
                format!(
                    "expected input_mode {:?} for overlay {:?}, got {:?}",
                    expected, overlays, s.input_mode
                ),
            ));
        }
    } else if !matches!(
        s.input_mode,
        InputMode::Normal | InputMode::WebInput | InputMode::PassThrough
    ) {
        return Some((
            "no-orphan-modal-mode".to_owned(),
            format!(
                "no overlay is open but input_mode is stuck in {:?}",
                s.input_mode
            ),
        ));
    }

    // 5. Navigation rail insets must match config rail position and collapsed state.
    let (left_inset, top_inset) = s.active_rail_insets(VIEWPORT_W);
    let expected_insets = match s.config.rail_position {
        RailPosition::Top => (0.0, SPACE_RAIL_HEIGHT),
        RailPosition::Left => (
            if s.config.sidebar_collapsed {
                SIDEBAR_WIDTH_COLLAPSED
            } else {
                SIDEBAR_WIDTH_EXPANDED
            },
            0.0,
        ),
    };
    if (left_inset - expected_insets.0).abs() > f32::EPSILON
        || (top_inset - expected_insets.1).abs() > f32::EPSILON
    {
        return Some((
            "rail-insets-match-config".to_owned(),
            format!(
                "expected rail insets {:?} for {:?}/collapsed={}, got ({left_inset}, {top_inset})",
                expected_insets, s.config.rail_position, s.config.sidebar_collapsed
            ),
        ));
    }

    // 6. Headless Rune layout must have zero overflow warnings.
    if !warnings.is_empty() {
        return Some((
            "zero-overflow".to_owned(),
            format!("Rune layout overflow warnings: {warnings:?}"),
        ));
    }

    None
}

impl UiAppHarness {
    pub fn open(stale_modal_bug: bool) -> Result<Self, Failure> {
        let (tx, rx) = mpsc::channel::<WorkerCmd>();
        let (init_tx, init_rx) = mpsc::channel::<Result<UiInspection, String>>();
        let worker = std::thread::spawn(move || {
            let mut inner = match InnerUi::open(stale_modal_bug) {
                Ok(inner) => {
                    let initial = inner.inspect();
                    let _ = init_tx.send(Ok(initial));
                    inner
                }
                Err(err) => {
                    let _ = init_tx.send(Err(err));
                    return;
                }
            };
            while let Ok(cmd) = rx.recv() {
                match cmd {
                    WorkerCmd::Apply { action, reply } => {
                        let res = inner.apply(action);
                        let _ = reply.send(res);
                    }
                    WorkerCmd::Shutdown => break,
                }
            }
        });

        let last = init_rx
            .recv()
            .map_err(|e| Failure::assert("open", format!("UI worker exited early: {e}")))?
            .map_err(|e| Failure::assert("open", e))?;

        Ok(Self {
            tx,
            worker: Some(worker),
            last,
        })
    }

    pub fn apply(&mut self, action: UiAction) -> Result<UiSnapshot, Failure> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(WorkerCmd::Apply {
                action,
                reply: reply_tx,
            })
            .map_err(|e| Failure::assert("send", format!("UI worker send failed: {e}")))?;
        let inspection = reply_rx
            .recv()
            .map_err(|e| Failure::assert("recv", format!("UI worker recv failed: {e}")))?;
        let snap = inspection.snapshot.clone();
        self.last = inspection;
        Ok(snap)
    }

    pub fn snapshot(&self) -> UiSnapshot {
        self.last.snapshot.clone()
    }
}

pub fn check_ui_invariants(app: &UiAppHarness) -> Result<(), Failure> {
    if let Some((name, msg)) = &app.last.invariant_violation {
        return Err(Failure::assert(name.clone(), msg.clone()));
    }
    expect_eq!("overflow-zero", app.last.snapshot.overflow_count, 0usize);
    Ok(())
}

pub struct UiAppHost;

impl Host for UiAppHost {
    type App = UiAppHarness;
    type Action = UiAction;
    type Reply = UiSnapshot;
    type Snap = UiSnapshot;

    fn open(&self, ctx: &HostCtx) -> Result<UiAppHarness, Failure> {
        UiAppHarness::open(ctx.bug.as_deref() == Some(BUG))
    }

    fn act(
        &self,
        app: &mut UiAppHarness,
        action: UiAction,
        _ctx: &HostCtx,
    ) -> Result<UiSnapshot, Failure> {
        app.apply(action)
    }

    fn observe(&self, app: &UiAppHarness, _ctx: &HostCtx) -> Option<UiSnapshot> {
        Some(app.snapshot())
    }
}

pub struct UiStateMachineTest;

impl Test for UiStateMachineTest {
    type State = UiOracleState;
    type Action = UiAction;

    fn info(&self) -> TestInfo {
        TestInfo {
            id: "ui-state-machine".to_owned(),
            description: Some(
                "SlatApp overlays, InputMode, Spaces/Slats, and async EngineMsg interleavings"
                    .to_owned(),
            ),
            max_steps: Some(14),
            bug: Some(BUG.to_owned()),
            services: None,
            hosts: vec!["ui".to_owned()],
            concurrency: None,
            allow_pending: None,
            processes: None,
        }
    }

    fn hosts(&self) -> Hosts {
        Hosts::new().host("ui", UiAppHost)
    }

    fn state(&self) -> UiOracleState {
        UiOracleState::default()
    }

    fn choices(&self, w: &World<'_, UiOracleState>) -> Vec<Choice<UiAction>> {
        let snap = &w.app::<UiAppHarness>("ui").last.snapshot;
        let space_count = snap.space_count;
        let slat_count = snap.active_slat_count;

        let mut c = vec![
            Choice::exact(UiAction::OpenSlat {
                url_idx: (w.step % 4) as u8,
            }),
            Choice::exact(UiAction::ToggleLayoutMode),
            Choice::exact(UiAction::ToggleOverview).weight(2),
            Choice::exact(UiAction::SwitchThemePreset {
                preset_idx: (w.step % ThemePreset::ALL.len()) as u8,
            })
            .weight(2),
            Choice::exact(UiAction::SwitchThemeMode {
                mode_idx: (w.step % 3) as u8,
            }),
            Choice::exact(UiAction::SwitchRailPosition {
                left: snap.rail_position != "Left",
            }),
            Choice::exact(UiAction::ToggleSidebarCollapsed),
            Choice::exact(UiAction::OpenOmnibar),
            Choice::exact(UiAction::OpenFind),
            Choice::exact(UiAction::OpenSettings).weight(2),
            Choice::exact(UiAction::OpenSpaceManager),
            Choice::exact(UiAction::OpenDownloads),
            Choice::exact(UiAction::OpenLibrary),
            Choice::exact(UiAction::OpenHelp),
            Choice::exact(UiAction::OpenContextMenu),
            Choice::exact(UiAction::OpenDeadboltPicker),
            Choice::exact(UiAction::EnterHintMode),
            Choice::exact(UiAction::PressEscape).weight(3),
            Choice::exact(UiAction::EngineSlatCrashed),
            Choice::exact(UiAction::EnginePasskeyPrompt),
            Choice::exact(UiAction::EngineDownloadStarted),
        ];
        if slat_count > 0 {
            c.push(Choice::exact(UiAction::CloseFocusedSlat));
        }
        if space_count < 4 {
            c.push(Choice::exact(UiAction::CreateSpace {
                name_idx: (w.step % 3) as u8,
            }));
        }
        if space_count > 1 {
            c.push(Choice::exact(UiAction::SwitchSpace {
                idx: (w.step % space_count) as u8,
            }));
            c.push(Choice::exact(UiAction::DeleteActiveSpace));
        }
        c
    }

    fn act(&self, w: &mut World<'_, UiOracleState>, action: UiAction) -> Result<(), Failure> {
        w.state.steps += 1;
        w.send("ui", action);
        Ok(())
    }

    fn reply(
        &self,
        _w: &mut World<'_, UiOracleState>,
        _sent: &Sent,
        _reply: serde_json::Value,
    ) -> Result<(), Failure> {
        Ok(())
    }

    fn check(&self, w: &World<'_, UiOracleState>) -> Result<(), Failure> {
        check_ui_invariants(w.app::<UiAppHarness>("ui"))
    }
}
