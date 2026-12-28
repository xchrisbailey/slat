//! Top-level `SlatApp` state, action dispatch, persistence, and Rune `AppSpec`.

use crate::engine_host::{
    EngineBackend, RealEngineHost, escape_key_host_msg, key_event_to_host_msg, rune_mods_to_ipc,
};
use crate::theme::{ThemePalette, color_scheme_of};
use crate::updater::{
    LiveUpdaterBackend, MockUpdaterBackend, UpdateProgress, UpdateState, UpdateUiEvent,
    UpdaterBackend,
};
use crate::views;
use crate::views::context_menu::{
    self, ContextMenuAction, ContextMenuState, actionable_count, nth_actionable,
};
use crate::views::deadbolt_ui::{DeadboltPickerState, SaveLoginBanner};
use crate::views::library_panel::{LibraryPanelState, LibraryTab};
use crate::views::passkey_ui::{PasskeyPromptKind, PasskeyPromptState, PendingConditionalPasskey};
use crate::views::settings_panel::{SettingsPanelState, SettingsTab};
use crate::views::space_manager::{SpaceManagerMode, SpaceManagerState};
use rune::{AppHandle, AppSpec, Cx, El, Key, KeyEvent, TextEdit, Tx, Waker, col, el, row};
use slat_core::store::Store;
use slat_core::{
    AccentColor, Action, BookmarkRecord, Config, CornerRadius, DownloadRecord, DownloadStatus,
    HintSession, HintStep, HistoryHit, InputMode, KeyRouter, KeyStroke, KeymapOverrides,
    LayoutMode, Modifiers, OverviewHintSession, OverviewHintStep, RailPosition, ResolvedInput,
    RouteOutcome, SlatGap, SlatId, SlatRect, SpaceContainer, SpaceId, ThemeMode, ThemePreset,
    UiFont, UiFontSize, WindowPadding, WorkspaceState, compute_overview_layout,
    compute_strip_layout, compute_tile_layout, ensure_focused_visible, resolve_omnibar_input,
};
use slat_deadbolt::{
    DeadboltBackend, DeadboltError, FillValues, GenerateRules, GeneratedPassword,
    LiveDeadboltBackend, LoginSummary, PasskeyAssertionResult, PasskeyCreateParams,
    PasskeyCreatedResult, PasskeyGetParams, PasskeyListResult, PasskeySummary, PasskeyVerify,
    SavedLogin, SubmitCheckResult, UnlockOutcome, VaultStatus, is_eligible_origin,
    validate_eligible_url,
};
use slat_ipc::{
    ContextMenuContext, EngineMsg, HostMsg, PasskeyAssertionPayload, PasskeyCreatedPayload,
    PasskeyReplyPayload,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::runtime::{Builder, Runtime};
use zeroize::Zeroizing;

/// Top HUD Space rail height in logical points.
pub const SPACE_RAIL_HEIGHT: f32 = 36.0;
/// Left collapsible Space sidebar width when expanded, in logical points.
pub const SIDEBAR_WIDTH_EXPANDED: f32 = 212.0;
/// Left collapsible Space sidebar width when collapsed, in logical points.
pub const SIDEBAR_WIDTH_COLLAPSED: f32 = 54.0;
/// Per-Slat header bar height in logical points.
pub const SLAT_HEADER_HEIGHT: f32 = 30.0;
/// Horizontal/tile gap between Slats in logical points.
pub const WORKSPACE_GAP: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OmnibarMode {
    NavigateCurrent,
    NavigateNewSlat,
    SpaceSwitcher,
}

#[derive(Debug, Clone)]
pub struct OmnibarState {
    pub open: bool,
    pub mode: OmnibarMode,
    pub query: TextEdit,
    pub bookmark_hits: Vec<BookmarkRecord>,
    pub history_hits: Vec<HistoryHit>,
    pub selected: usize,
}

impl Default for OmnibarState {
    fn default() -> Self {
        Self {
            open: false,
            mode: OmnibarMode::NavigateCurrent,
            query: TextEdit::new(""),
            bookmark_hits: Vec::new(),
            history_hits: Vec::new(),
            selected: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FindBarState {
    pub open: bool,
    pub query: TextEdit,
    pub count: u32,
    pub active_ordinal: u32,
}

impl Default for FindBarState {
    fn default() -> Self {
        Self {
            open: false,
            query: TextEdit::new(""),
            count: 0,
            active_ordinal: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginFormContext {
    pub frame_id: String,
    pub origin: String,
    pub has_username: bool,
    pub has_password: bool,
    pub is_new_password: bool,
}

#[derive(Debug)]
pub enum DeadboltUiEvent {
    StatusChanged(VaultStatus),
    Unlocked(Result<UnlockOutcome, DeadboltError>),
    LoginsLoaded {
        origin: String,
        result: Result<Vec<LoginSummary>, DeadboltError>,
    },
    FillReady {
        slat_id: SlatId,
        frame_id: String,
        copy_otp_only: bool,
        result: Result<Zeroizing<FillValues>, DeadboltError>,
    },
    PasswordGenerated {
        slat_id: SlatId,
        frame_id: String,
        result: Result<Zeroizing<GeneratedPassword>, DeadboltError>,
    },
    SubmitChecked {
        banner: Option<SaveLoginBanner>,
    },
    Saved(Result<SavedLogin, DeadboltError>),
    PasskeysListed {
        request_id: u64,
        conditional: bool,
        slat_id: SlatId,
        result: Result<PasskeyListResult, DeadboltError>,
    },
    PasskeyCreated {
        slat_id: SlatId,
        request_id: u64,
        result: Result<PasskeyCreatedResult, DeadboltError>,
    },
    PasskeyAssertion {
        slat_id: SlatId,
        request_id: u64,
        conditional: bool,
        result: Result<PasskeyAssertionResult, DeadboltError>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadToast {
    pub download_id: u64,
    pub filename: String,
    pub url: String,
    pub received_bytes: u64,
    pub total_bytes: Option<u64>,
    pub done: bool,
    pub success: bool,
    pub path: Option<PathBuf>,
    pub error: Option<String>,
}

/// State for the zoomed-out Space Overview floating grid.
#[derive(Debug, Clone, Default)]
pub struct OverviewState {
    pub open: bool,
    pub session: Option<OverviewHintSession>,
    pub selected_index: usize,
}

impl OverviewState {
    pub fn close(&mut self) {
        self.open = false;
        self.session = None;
    }
}

/// Core Slat desktop application state driven by `rune::AppSpec`.
pub struct SlatApp {
    pub rt: Arc<Runtime>,
    pub workspace: WorkspaceState,
    pub config: Config,
    pub config_path: Option<PathBuf>,
    pub store: Store,
    pub engine: Box<dyn EngineBackend>,
    pub deadbolt: Arc<dyn DeadboltBackend>,
    pub vault_status: VaultStatus,
    pub vault_rx: Option<tokio::sync::watch::Receiver<VaultStatus>>,
    pub input_mode: InputMode,
    pub key_router: KeyRouter,
    pub omnibar: OmnibarState,
    pub find_bar: FindBarState,
    pub downloads: Vec<DownloadToast>,
    pub download_history: Vec<DownloadRecord>,
    pub downloads_open: bool,
    pub library: LibraryPanelState,
    pub library_bookmarks: Vec<BookmarkRecord>,
    pub library_history: Vec<HistoryHit>,
    pub bookmarked_urls: HashSet<String>,
    pub devtools_by_target: HashMap<SlatId, SlatId>,
    pub hint_session: Option<HintSession>,
    pub hint_new_slat_pending: bool,
    pub overview: OverviewState,
    pub deadbolt_picker: DeadboltPickerState,
    pub passkey_prompt: PasskeyPromptState,
    pub conditional_passkeys: HashMap<SlatId, PendingConditionalPasskey>,
    pub active_passkey_task: Option<(u64, tokio::task::JoinHandle<()>)>,
    pub help_open: bool,
    pub settings: SettingsPanelState,
    pub space_manager: SpaceManagerState,
    pub context_menu: ContextMenuState,
    pub pending_font_sync: bool,
    pub save_banner: Option<SaveLoginBanner>,
    pub login_forms: HashMap<SlatId, LoginFormContext>,
    pub target_strip_scroll_x: f32,
    pub last_viewport: (f32, f32, f32),
    pub visibility_cache: HashMap<SlatId, (bool, u32, u32)>,
    pub created_slats: HashMap<SlatId, bool>,
    pub surfaces: HashMap<SlatId, rune::NativeSurface>,
    pub status_notice: Option<String>,
    pub last_clipboard_copy: Option<String>,
    pub dirty: bool,
    pub dirty_since: Option<Instant>,
    pub waker: Option<Waker>,
    pub app_handle: Option<AppHandle<SlatApp>>,
    pub deadbolt_msg_tx: mpsc::Sender<DeadboltUiEvent>,
    pub deadbolt_msg_rx: mpsc::Receiver<DeadboltUiEvent>,
    pub updater: Arc<dyn UpdaterBackend>,
    pub update_state: UpdateState,
    pub update_msg_tx: mpsc::Sender<UpdateUiEvent>,
    pub update_msg_rx: mpsc::Receiver<UpdateUiEvent>,
    auto_check_updates_flag: Arc<AtomicBool>,
}

impl SlatApp {
    /// Constructs `SlatApp` from explicit backends (used by tests and `--smoke`).
    pub fn with_backends(
        rt: Arc<Runtime>,
        config: Config,
        store: Store,
        engine: Box<dyn EngineBackend>,
        deadbolt: Arc<dyn DeadboltBackend>,
    ) -> Self {
        let workspace =
            store.load_workspace().ok().flatten().unwrap_or_else(|| {
                WorkspaceState::new_with_initial_slat(&config.default_new_slat_url)
            });
        let key_router = KeyRouter::new(config.keybindings.clone());
        let vault_rx = Some(deadbolt.subscribe_status());
        let vault_status = vault_rx
            .as_ref()
            .map(|r| *r.borrow())
            .unwrap_or(VaultStatus::NotRunning);
        let target_strip_scroll_x = workspace.active_space().strip_scroll_x;
        let download_history = store.list_downloads(100).unwrap_or_default();
        let library_bookmarks = store.list_bookmarks(500).unwrap_or_default();
        let library_history = store
            .search_history("", now_epoch_secs(), 500)
            .unwrap_or_default();
        let bookmarked_urls = library_bookmarks.iter().map(|b| b.url.clone()).collect();
        let (deadbolt_msg_tx, deadbolt_msg_rx) = mpsc::channel();
        let (update_msg_tx, update_msg_rx) = mpsc::channel();
        let auto_check_updates_flag = Arc::new(AtomicBool::new(config.auto_check_updates));

        let mut app = Self {
            rt,
            workspace,
            config,
            config_path: None,
            store,
            engine,
            deadbolt,
            vault_status,
            vault_rx,
            input_mode: InputMode::Normal,
            key_router,
            omnibar: OmnibarState::default(),
            find_bar: FindBarState::default(),
            downloads: Vec::new(),
            download_history,
            downloads_open: false,
            library: LibraryPanelState::default(),
            library_bookmarks,
            library_history,
            bookmarked_urls,
            devtools_by_target: HashMap::new(),
            hint_session: None,
            hint_new_slat_pending: false,
            overview: OverviewState::default(),
            deadbolt_picker: DeadboltPickerState::default(),
            passkey_prompt: PasskeyPromptState::default(),
            conditional_passkeys: HashMap::new(),
            active_passkey_task: None,
            help_open: false,
            settings: SettingsPanelState::default(),
            space_manager: SpaceManagerState::default(),
            context_menu: ContextMenuState::default(),
            pending_font_sync: true,
            save_banner: None,
            login_forms: HashMap::new(),
            target_strip_scroll_x,
            last_viewport: (1360.0, 860.0 - SPACE_RAIL_HEIGHT, 2.0),
            visibility_cache: HashMap::new(),
            created_slats: HashMap::new(),
            surfaces: HashMap::new(),
            status_notice: None,
            last_clipboard_copy: None,
            dirty: false,
            dirty_since: None,
            waker: None,
            app_handle: None,
            deadbolt_msg_tx,
            deadbolt_msg_rx,
            updater: Arc::new(MockUpdaterBackend::idle()),
            update_state: UpdateState::Idle,
            update_msg_tx,
            update_msg_rx,
            auto_check_updates_flag,
        };
        app.ensure_initial_slats_created();
        app
    }

    /// Initializes the live desktop `SlatApp` connecting to `Slat Engine.app` and Deadbolt daemon.
    pub fn connect_live() -> Result<Self, String> {
        let rt = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|e| format!("tokio runtime: {e}"))?,
        );
        let config_path = Config::default_path();
        let config = config_path
            .as_deref()
            .map(Config::load_or_default)
            .unwrap_or_default();
        let store = match Store::default_db_path() {
            Some(p) => Store::open(&p).map_err(|e| format!("store open: {e}"))?,
            None => Store::open_in_memory().map_err(|e| format!("store open: {e}"))?,
        };
        let engine = Box::new(RealEngineHost::start(
            Arc::clone(&rt),
            config.widevine_cdm_path.clone(),
        )?);
        let deadbolt: Arc<dyn DeadboltBackend> = {
            let _guard = rt.enter();
            Arc::new(LiveDeadboltBackend::spawn_default())
        };
        let mut app = Self::with_backends(rt, config, store, engine, deadbolt);
        app.set_updater(Arc::new(LiveUpdaterBackend::new()));
        app.config_path = config_path;
        Ok(app)
    }

    pub fn set_updater(&mut self, updater: Arc<dyn UpdaterBackend>) {
        self.updater = updater;
    }

    pub fn set_config_path(&mut self, path: Option<PathBuf>) {
        self.config_path = path;
    }

    fn ensure_initial_slats_created(&mut self) {
        let (vw, vh, scale) = self.last_viewport;
        let active_slats: Vec<(SlatId, String)> = self
            .workspace
            .spaces
            .iter()
            .flat_map(|sp| sp.slats.iter().map(|sl| (sl.id, sl.url.clone())))
            .collect();
        for (slat_id, url) in active_slats {
            self.create_slat_in_engine(slat_id, &url, vw, vh, scale);
        }
        self.sync_visibility(vw, vh, scale);
        if let Some(slat_id) = self.workspace.active_space().focused_slat {
            self.engine.send(HostMsg::FocusSlat {
                slat_id,
                focused: true,
            });
        }
    }

    fn container_id_for_slat(&self, slat_id: SlatId) -> Option<String> {
        self.workspace
            .spaces
            .iter()
            .find(|sp| sp.slats.iter().any(|sl| sl.id == slat_id))
            .and_then(|sp| sp.container.isolated_id())
            .map(str::to_string)
    }

    fn create_slat_in_engine(&mut self, slat_id: SlatId, url: &str, vw: f32, vh: f32, scale: f32) {
        if self.created_slats.contains_key(&slat_id) {
            return;
        }
        self.created_slats.insert(slat_id, true);
        let container_id = self.container_id_for_slat(slat_id);
        let surface = self.engine.surface_for(slat_id);
        self.surfaces.insert(slat_id, surface);
        self.engine.send(HostMsg::CreateSlat {
            slat_id,
            url: url.to_string(),
            width_pt: vw.max(1.0),
            height_pt: (vh - SLAT_HEADER_HEIGHT).max(1.0),
            scale,
            container_id,
        });
        self.apply_site_prefs_for_url(slat_id, url);
    }

    fn apply_site_prefs_for_url(&mut self, slat_id: SlatId, raw_url: &str) {
        let Ok(parsed) = url::Url::parse(raw_url) else {
            return;
        };
        let Some(host) = parsed.host_str() else {
            return;
        };
        if let Ok(pref) = self.store.get_site_pref(host) {
            if let Some(slat) = self.workspace.slat_mut(slat_id) {
                slat.zoom_level = pref.zoom_level;
            }
            self.engine.send(HostMsg::SetZoom {
                slat_id,
                zoom_level: pref.zoom_level,
            });
            self.engine.send(HostMsg::SetSiteShield {
                host: host.to_string(),
                enabled: pref.shield_enabled,
            });
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        if self.dirty_since.is_none() {
            self.dirty_since = Some(Instant::now());
        }
    }

    pub fn flush_persistence(&mut self) {
        if self.dirty {
            if self.devtools_by_target.is_empty() {
                let _ = self.store.save_workspace(&self.workspace);
            } else {
                let mut snapshot = self.workspace.clone();
                let ephemeral: HashSet<SlatId> =
                    self.devtools_by_target.values().copied().collect();
                for sp in &mut snapshot.spaces {
                    sp.slats.retain(|s| !ephemeral.contains(&s.id));
                    if let Some(f) = sp.focused_slat
                        && ephemeral.contains(&f)
                    {
                        sp.focused_slat = sp.slats.first().map(|s| s.id);
                    }
                }
                let _ = self.store.save_workspace(&snapshot);
            }
            self.dirty = false;
            self.dirty_since = None;
        }
    }

    pub fn active_layout_rects(&self, vw: f32, vh: f32) -> (Vec<SlatRect>, Option<String>) {
        let space = self.workspace.active_space();
        let pad = self.config.window_padding.pts();
        let gap = self.config.slat_gap.pts();
        let inner_w = (vw - pad * 2.0).max(1.0);
        let inner_h = (vh - pad * 2.0).max(1.0);
        let (mut rects, pill) = match space.layout_mode {
            LayoutMode::Strip => {
                let layout = compute_strip_layout(space, inner_w, inner_h, gap);
                (layout.rects, None)
            }
            LayoutMode::Tile => {
                let layout = compute_tile_layout(space, inner_w, inner_h, gap);
                (layout.rects, layout.pagination.pill_text())
            }
        };
        if pad > 0.0 {
            for r in &mut rects {
                r.x += pad;
                r.y += pad;
            }
        }
        (rects, pill)
    }

    /// Syncs `HostMsg::SetVisibility` for active space Slats and hides Slats in inactive spaces.
    pub fn sync_visibility(&mut self, vw: f32, vh: f32, scale: f32) {
        self.last_viewport = (vw, vh, scale);
        let active_space_id = self.workspace.active_space;
        let (rects, _) = self.active_layout_rects(vw, vh);

        for rect in rects {
            let visible = rect.visible || rect.preload;
            let w_pt = rect.width.max(1.0);
            let h_pt = (rect.height - SLAT_HEADER_HEIGHT).max(1.0);
            let key = (
                visible,
                w_pt.round().max(1.0) as u32,
                h_pt.round().max(1.0) as u32,
            );
            if self.visibility_cache.get(&rect.slat_id) != Some(&key) {
                self.visibility_cache.insert(rect.slat_id, key);
                self.engine.send(HostMsg::SetVisibility {
                    slat_id: rect.slat_id,
                    visible,
                    width_pt: w_pt,
                    height_pt: h_pt,
                    scale,
                });
            }
        }

        let inactive_w = vw.max(1.0);
        let inactive_h = (vh - SLAT_HEADER_HEIGHT).max(1.0);
        let inactive_key = (
            false,
            inactive_w.round().max(1.0) as u32,
            inactive_h.round().max(1.0) as u32,
        );
        for space in &self.workspace.spaces {
            if space.id == active_space_id {
                continue;
            }
            for slat in &space.slats {
                if self.visibility_cache.get(&slat.id) != Some(&inactive_key) {
                    self.visibility_cache.insert(slat.id, inactive_key);
                    self.engine.send(HostMsg::SetVisibility {
                        slat_id: slat.id,
                        visible: false,
                        width_pt: inactive_w,
                        height_pt: inactive_h,
                        scale,
                    });
                }
            }
        }
    }

    pub fn reframe_strip_to_focused(&mut self) {
        let (vw, _, _) = self.last_viewport;
        let pad = self.config.window_padding.pts();
        let gap = self.config.slat_gap.pts();
        let inner_w = (vw - pad * 2.0).max(1.0);
        let space = self.workspace.active_space();
        if space.layout_mode == LayoutMode::Strip {
            self.target_strip_scroll_x = ensure_focused_visible(space, inner_w, gap);
        }
    }

    pub fn step_strip_scroll_animation(&mut self) -> bool {
        let space = self.workspace.active_space_mut();
        if space.layout_mode != LayoutMode::Strip {
            return false;
        }
        let diff = self.target_strip_scroll_x - space.strip_scroll_x;
        if diff.abs() <= 0.5 {
            if diff != 0.0 {
                space.strip_scroll_x = self.target_strip_scroll_x;
                return true;
            }
            return false;
        }
        space.strip_scroll_x += diff * 0.28;
        true
    }

    /// Syncs layout geometry and backing scale whenever the workspace canvas resizes.
    pub fn sync_viewport(&mut self, vw: f32, vh: f32, scale: f32) {
        if vw <= 1.0 || vh <= 1.0 {
            return;
        }
        let (prev_w, prev_h, prev_scale) = self.last_viewport;
        if (vw - prev_w).abs() > 0.5
            || (vh - prev_h).abs() > 0.5
            || (scale - prev_scale).abs() > 0.01
        {
            self.sync_visibility(vw, vh, scale);
            self.reframe_strip_to_focused();
        }
    }

    pub fn pan_strip_horizontal(&mut self, dx: f32) {
        let (vw, vh, _) = self.last_viewport;
        let pad = self.config.window_padding.pts();
        let gap = self.config.slat_gap.pts();
        let inner_w = (vw - pad * 2.0).max(1.0);
        let inner_h = (vh - pad * 2.0).max(1.0);
        let space = self.workspace.active_space_mut();
        if space.layout_mode != LayoutMode::Strip {
            return;
        }
        let layout = compute_strip_layout(space, inner_w, inner_h, gap);
        let next = (space.strip_scroll_x - dx).clamp(0.0, layout.max_scroll_x);
        space.strip_scroll_x = next;
        self.target_strip_scroll_x = next;
        self.mark_dirty();
    }

    /// Closes every mutually-exclusive modal/overlay (cancelling any open passkey prompt).
    fn close_all_overlays(&mut self) {
        if self.passkey_prompt.open {
            self.cancel_passkey_prompt();
        }
        self.omnibar.open = false;
        self.find_bar.open = false;
        self.hint_session = None;
        self.overview.close();
        self.deadbolt_picker.open = false;
        self.help_open = false;
        self.settings.open = false;
        self.settings.recording_action = None;
        self.space_manager.open = false;
        self.space_manager.confirm_delete = false;
        self.context_menu.open = false;
        self.downloads_open = false;
        self.library.open = false;
    }

    pub fn open_omnibar(&mut self, mode: OmnibarMode, prefill: &str) {
        self.close_all_overlays();
        self.omnibar.open = true;
        self.omnibar.mode = mode;
        self.omnibar.query = TextEdit::new(prefill);
        let len = self.omnibar.query.text.len();
        self.omnibar.query.anchor = len;
        self.omnibar.query.focus = len;
        self.omnibar.selected = 0;
        self.input_mode = InputMode::Omnibar;
        self.refresh_omnibar_hits();
    }

    pub fn refresh_omnibar_hits(&mut self) {
        let q = self.omnibar.query.text.trim();
        let now = now_epoch_secs();
        self.omnibar.bookmark_hits = self.store.search_bookmarks(q, 5).unwrap_or_default();
        self.omnibar.history_hits = self.store.search_history(q, now, 8).unwrap_or_default();
    }

    pub fn open_slat(&mut self, url: &str) -> SlatId {
        let (vw, vh, scale) = self.last_viewport;
        let slat_id = self.workspace.open_slat_adjacent(None, url, true);
        self.create_slat_in_engine(slat_id, url, vw, vh, scale);
        self.reframe_strip_to_focused();
        self.sync_visibility(vw, vh, scale);
        self.mark_dirty();
        slat_id
    }

    pub fn close_slat_by_id(&mut self, slat_id: SlatId) {
        if let Some(target_id) = self.devtools_target_for(slat_id) {
            self.close_devtools_for_target(target_id);
            self.focus_slat(target_id);
            if self.overview.open {
                self.refresh_overview_session();
            }
            return;
        }
        if self.devtools_by_target.contains_key(&slat_id) {
            self.close_devtools_for_target(slat_id);
        }
        if self.workspace.close_slat(slat_id).is_some() {
            self.conditional_passkeys.remove(&slat_id);
            if self.context_menu.open && self.context_menu.slat_id == Some(slat_id) {
                self.close_context_menu();
            }
            if self.passkey_prompt.open && self.passkey_prompt.slat_id == Some(slat_id) {
                let req_id = self.passkey_prompt.request_id;
                self.abort_active_passkey_task(Some(req_id));
                self.passkey_prompt.open = false;
                if self.input_mode == InputMode::PasskeyPrompt {
                    self.input_mode = InputMode::Normal;
                }
            }
            self.engine.send(HostMsg::CloseSlat { slat_id });
            self.engine.unregister_surface(slat_id);
            self.surfaces.remove(&slat_id);
            self.created_slats.remove(&slat_id);
            self.visibility_cache.remove(&slat_id);
            if self.overview.open {
                self.refresh_overview_session();
            }
            let (vw, vh, scale) = self.last_viewport;
            self.reframe_strip_to_focused();
            self.sync_visibility(vw, vh, scale);
            self.mark_dirty();
        }
    }

    pub fn focus_slat(&mut self, slat_id: SlatId) {
        let (vw, vh, scale) = self.last_viewport;
        let pad = self.config.window_padding.pts();
        let gap = self.config.slat_gap.pts();
        let inner_w = (vw - pad * 2.0).max(1.0);
        let inner_h = (vh - pad * 2.0).max(1.0);
        let space = self.workspace.active_space_mut();
        if space.slats.iter().any(|s| s.id == slat_id) {
            space.focused_slat = Some(slat_id);
            if space.layout_mode == LayoutMode::Tile {
                let layout = compute_tile_layout(space, inner_w, inner_h, gap);
                space.tile_window_start = layout.pagination.start_index;
            }
            self.engine.send(HostMsg::FocusSlat {
                slat_id,
                focused: true,
            });
            self.reframe_strip_to_focused();
            self.sync_visibility(vw, vh, scale);
            self.mark_dirty();
        }
    }

    pub fn navigate_focused(&mut self, url: &str) {
        let Some(slat_id) = self.workspace.active_space().focused_slat else {
            self.open_slat(url);
            return;
        };
        if let Some(slat) = self.workspace.slat_mut(slat_id) {
            slat.url = url.to_string();
        }
        self.engine.send(HostMsg::Navigate {
            slat_id,
            url: url.to_string(),
        });
        self.apply_site_prefs_for_url(slat_id, url);
        self.mark_dirty();
    }

    pub fn toggle_shield_for_focused(&mut self) {
        let Some(slat) = self.workspace.active_space().focused() else {
            return;
        };
        let Ok(parsed) = url::Url::parse(&slat.url) else {
            return;
        };
        let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
            return;
        };
        let mut pref = self.store.get_site_pref(&host).unwrap_or_default();
        pref.shield_enabled = !pref.shield_enabled;
        let _ = self.store.set_site_pref(&host, pref);
        self.engine.send(HostMsg::SetSiteShield {
            host: host.clone(),
            enabled: pref.shield_enabled,
        });
        self.status_notice = Some(format!(
            "Shield {} for {host}",
            if pref.shield_enabled { "ON" } else { "OFF" }
        ));
    }

    pub fn run_command(&mut self, name: &str, args: &str) {
        match name {
            "space" => {
                let mut parts = args.splitn(2, char::is_whitespace);
                let sub = parts.next().unwrap_or("");
                let rest = parts.next().unwrap_or("").trim();
                match sub {
                    "new" => {
                        let label = if rest.is_empty() { "Space" } else { rest };
                        self.create_space_with_container(label, SpaceContainer::Shared);
                    }
                    "rename" => {
                        let active = self.workspace.active_space;
                        if self.workspace.rename_space(active, rest) {
                            self.mark_dirty();
                        }
                    }
                    "delete" => {
                        let active = self.workspace.active_space;
                        if self.delete_space_by_id(active) {
                            self.status_notice = Some("Deleted Space".to_string());
                        } else {
                            self.status_notice = Some("Cannot delete the last Space".to_string());
                        }
                    }
                    "container" => {
                        let trimmed = rest.trim();
                        let next_container = if trimmed.eq_ignore_ascii_case("shared")
                            || trimmed.eq_ignore_ascii_case("default")
                        {
                            Some(SpaceContainer::Shared)
                        } else if let Some(after) = trimmed.strip_prefix("isolated") {
                            let explicit = after.trim();
                            let raw = if explicit.is_empty() {
                                self.workspace.active_space().name.clone()
                            } else {
                                explicit.to_string()
                            };
                            SpaceContainer::normalize_id(&raw).map(SpaceContainer::Isolated)
                        } else {
                            SpaceContainer::normalize_id(trimmed).map(SpaceContainer::Isolated)
                        };
                        if let Some(container) = next_container {
                            let active = self.workspace.active_space;
                            self.set_space_container_by_id(active, container.clone());
                            self.status_notice = Some(match container {
                                SpaceContainer::Shared => "Container: Shared".to_string(),
                                SpaceContainer::Isolated(id) => {
                                    format!("Container: {id} (isolated)")
                                }
                            });
                        } else {
                            self.status_notice =
                                Some("Usage: :space container <shared|name>".to_string());
                        }
                    }
                    _ => {}
                }
            }
            "spaces" => {
                self.open_space_manager(None);
            }
            "tile" => {
                self.workspace.active_space_mut().layout_mode = LayoutMode::Tile;
                let (vw, vh, scale) = self.last_viewport;
                self.sync_visibility(vw, vh, scale);
                self.mark_dirty();
            }
            "strip" => {
                self.workspace.active_space_mut().layout_mode = LayoutMode::Strip;
                let (vw, vh, scale) = self.last_viewport;
                self.reframe_strip_to_focused();
                self.sync_visibility(vw, vh, scale);
                self.mark_dirty();
            }
            "overview" => {
                self.open_overview();
            }
            "shield" => self.toggle_shield_for_focused(),
            "update-filters" => {
                self.engine.send(HostMsg::ReloadFilters);
                self.status_notice = Some("Reloaded local filter lists".to_string());
            }
            "theme" => {
                let lower = args.trim().to_ascii_lowercase();
                match lower.as_str() {
                    "light" => self.set_theme_mode(ThemeMode::Light),
                    "dark" => self.set_theme_mode(ThemeMode::Dark),
                    "system" => self.set_theme_mode(ThemeMode::System),
                    _ => {
                        if let Some(preset) = ThemePreset::parse_cli(&lower) {
                            self.set_theme_preset(preset, None);
                        } else {
                            self.status_notice = Some(
                                "Themes: classic, neo-tokyo, macos, studio, aurora, light, dark, system"
                                    .to_string(),
                            );
                        }
                    }
                }
            }
            "rail" => {
                if let Some(pos) = RailPosition::parse_cli(args) {
                    self.set_rail_position(pos);
                } else {
                    self.status_notice = Some("Usage: :rail <top|left>".to_string());
                }
            }
            "sidebar" => self.toggle_sidebar_collapsed(),
            "help" | "keys" => self.open_help(),
            "downloads" | "dl" => self.open_downloads_panel(),
            "devtools" | "inspect" => self.toggle_devtools_for_focused(),
            "bookmark" | "bm" => {
                if let Some(slat) = self.workspace.active_space().focused().cloned() {
                    if args.is_empty() {
                        self.toggle_bookmark_for_slat(slat.id);
                    } else {
                        self.save_bookmark_for_slat(slat.id, args);
                    }
                }
            }
            "bookmarks" | "bms" => self.open_library(LibraryTab::Bookmarks),
            "history" | "hist" => self.open_library(LibraryTab::History),
            "settings" | "prefs" | "config" => self.open_settings(),
            "update" => {
                if args.trim().eq_ignore_ascii_case("check") {
                    self.check_for_updates(true);
                } else if matches!(self.update_state, UpdateState::Available(_)) {
                    self.install_available_update();
                } else {
                    self.check_for_updates(true);
                    self.status_notice = Some("Checking for updates…".to_string());
                }
            }
            _ => {
                self.status_notice = Some(format!("Unknown command: :{name}"));
            }
        }
    }

    pub fn submit_omnibar(&mut self, raw: &str) {
        let mode = self.omnibar.mode;
        self.omnibar.open = false;
        self.input_mode = InputMode::Normal;

        if mode == OmnibarMode::SpaceSwitcher {
            let trimmed = raw.trim().to_ascii_lowercase();
            if let Some(space) = self
                .workspace
                .spaces
                .iter()
                .find(|s| s.name.to_ascii_lowercase().contains(&trimmed))
            {
                let id = space.id;
                self.switch_space_id(id);
                return;
            }
        }

        match resolve_omnibar_input(raw, &self.config.search_engine_url) {
            ResolvedInput::Command { name, args } => self.run_command(&name, &args),
            ResolvedInput::Navigate(url) => match mode {
                OmnibarMode::NavigateNewSlat => {
                    self.open_slat(&url);
                }
                OmnibarMode::NavigateCurrent | OmnibarMode::SpaceSwitcher => {
                    self.navigate_focused(&url);
                }
            },
        }
    }

    pub fn switch_space_id(&mut self, id: SpaceId) {
        if self.workspace.switch_space(id) {
            let (vw, vh, scale) = self.last_viewport;
            self.target_strip_scroll_x = self.workspace.active_space().strip_scroll_x;
            self.reframe_strip_to_focused();
            self.sync_visibility(vw, vh, scale);
            if self.overview.open {
                self.input_mode = InputMode::Overview;
                self.refresh_overview_session();
            }
            self.mark_dirty();
        }
    }

    pub fn refresh_overview_session(&mut self) {
        let space = self.workspace.active_space();
        let ids: Vec<SlatId> = space.slats.iter().map(|s| s.id).collect();
        self.overview.session = Some(OverviewHintSession::new(&ids));
        self.overview.selected_index = space
            .focused_index()
            .unwrap_or(0)
            .min(ids.len().saturating_sub(1));
    }

    pub fn open_overview(&mut self) {
        self.close_all_overlays();
        self.overview.open = true;
        self.input_mode = InputMode::Overview;
        self.refresh_overview_session();
    }

    pub fn close_overview(&mut self) {
        self.overview.close();
        if self.input_mode == InputMode::Overview {
            self.input_mode = InputMode::Normal;
        }
    }

    pub fn toggle_overview(&mut self) {
        if self.overview.open {
            self.close_overview();
        } else {
            self.open_overview();
        }
    }

    pub fn jump_to_slat_from_overview(&mut self, slat_id: SlatId) {
        self.close_overview();
        self.focus_slat(slat_id);
    }

    pub fn dispatch_action(&mut self, action: Action) -> bool {
        let (vw, vh, scale) = self.last_viewport;
        match action {
            Action::OpenOmnibar => {
                let url = self
                    .workspace
                    .active_space()
                    .focused()
                    .map(|s| s.url.clone())
                    .unwrap_or_default();
                self.open_omnibar(OmnibarMode::NavigateCurrent, &url);
            }
            Action::OpenOmnibarNewSlat => self.open_omnibar(OmnibarMode::NavigateNewSlat, ""),
            Action::OpenSpaceSwitcher => self.open_omnibar(OmnibarMode::SpaceSwitcher, ""),
            Action::FocusSlatDelta(delta) => {
                if let Some(slat_id) = self.workspace.focus_slat_delta(delta) {
                    self.engine.send(HostMsg::FocusSlat {
                        slat_id,
                        focused: true,
                    });
                    self.reframe_strip_to_focused();
                    self.sync_visibility(vw, vh, scale);
                    self.mark_dirty();
                }
            }
            Action::MoveSlatDelta(delta) => {
                if self.workspace.move_slat_delta(delta).is_some() {
                    self.reframe_strip_to_focused();
                    self.sync_visibility(vw, vh, scale);
                    self.mark_dirty();
                }
            }
            Action::CycleWidthPreset => {
                if self.workspace.cycle_width_preset().is_some() {
                    self.reframe_strip_to_focused();
                    self.sync_visibility(vw, vh, scale);
                    self.mark_dirty();
                }
            }
            Action::ToggleLayoutMode => {
                self.workspace.toggle_layout_mode();
                self.reframe_strip_to_focused();
                self.sync_visibility(vw, vh, scale);
                self.mark_dirty();
            }
            Action::ToggleOverview => {
                self.toggle_overview();
            }
            Action::SwitchSpace(one_based) => {
                if self.workspace.switch_space_index(one_based).is_some() {
                    self.target_strip_scroll_x = self.workspace.active_space().strip_scroll_x;
                    self.reframe_strip_to_focused();
                    self.sync_visibility(vw, vh, scale);
                    if self.overview.open {
                        self.input_mode = InputMode::Overview;
                        self.refresh_overview_session();
                    }
                    self.mark_dirty();
                }
            }
            Action::NewSlat => {
                let default_url = self.config.default_new_slat_url.clone();
                self.open_slat(&default_url);
            }
            Action::CloseSlat => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.close_slat_by_id(slat_id);
                }
            }
            Action::ReopenClosedSlat => {
                if let Some((_space_id, slat_id)) = self.workspace.reopen_closed_slat()
                    && let Some((_, slat)) = self.workspace.slat(slat_id)
                {
                    let url = slat.url.clone();
                    self.create_slat_in_engine(slat_id, &url, vw, vh, scale);
                    self.reframe_strip_to_focused();
                    self.sync_visibility(vw, vh, scale);
                    self.mark_dirty();
                }
            }
            Action::Reload => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(HostMsg::Reload { slat_id });
                }
            }
            Action::GoBack => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(HostMsg::GoBack { slat_id });
                }
            }
            Action::GoForward => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(HostMsg::GoForward { slat_id });
                }
            }
            Action::ScrollBy { dx, dy } => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(HostMsg::ScrollBy {
                        slat_id,
                        dx: dx as f32,
                        dy: dy as f32,
                    });
                }
            }
            Action::ScrollTop => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(HostMsg::ScrollTo {
                        slat_id,
                        edge: slat_ipc::protocol::ScrollEdge::Top,
                    });
                }
            }
            Action::ScrollBottom => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(HostMsg::ScrollTo {
                        slat_id,
                        edge: slat_ipc::protocol::ScrollEdge::Bottom,
                    });
                }
            }
            Action::CopyUrl => {
                if let Some(slat) = self.workspace.active_space().focused() {
                    self.last_clipboard_copy = Some(slat.url.clone());
                    self.status_notice = Some(format!("Copied {}", slat.url));
                }
            }
            Action::EnterHintMode { new_slat } => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.close_all_overlays();
                    self.hint_new_slat_pending = new_slat;
                    self.input_mode = InputMode::Hint;
                    self.engine.send(HostMsg::ScanHints { slat_id });
                }
            }
            Action::EnterPassThrough => {
                self.close_all_overlays();
                self.input_mode = InputMode::PassThrough;
            }
            Action::ExitToNormal => {
                if self.passkey_prompt.open {
                    self.cancel_passkey_prompt();
                }
                let had_chrome_mode = self.omnibar.open
                    || self.find_bar.open
                    || self.hint_session.is_some()
                    || self.overview.open
                    || self.deadbolt_picker.open
                    || self.help_open
                    || self.settings.open
                    || self.space_manager.open
                    || self.context_menu.open
                    || self.downloads_open
                    || self.library.open
                    || self.input_mode != InputMode::Normal;
                self.omnibar.open = false;
                self.find_bar.open = false;
                self.hint_session = None;
                self.overview.close();
                self.deadbolt_picker.open = false;
                self.help_open = false;
                self.settings.open = false;
                self.space_manager.open = false;
                self.space_manager.confirm_delete = false;
                self.context_menu.open = false;
                self.downloads_open = false;
                self.library.open = false;
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(HostMsg::StopFind { slat_id });
                    if !had_chrome_mode {
                        self.engine.send(escape_key_host_msg(slat_id));
                    }
                }
                self.input_mode = InputMode::Normal;
            }
            Action::BlurPageInput => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(escape_key_host_msg(slat_id));
                    if let Some(slat) = self.workspace.slat_mut(slat_id) {
                        slat.input_focused = false;
                    }
                    self.engine.send(HostMsg::BlurActiveInput { slat_id });
                }
                self.input_mode = InputMode::Normal;
            }
            Action::OpenFind => {
                self.close_all_overlays();
                self.find_bar.open = true;
                self.input_mode = InputMode::Find;
            }
            Action::OpenDeadboltPicker => {
                self.open_deadbolt_picker();
            }
            Action::ToggleHelp => {
                self.toggle_help();
            }
            Action::ToggleDownloads => {
                self.toggle_downloads_panel();
            }
            Action::ToggleDevTools => {
                self.toggle_devtools_for_focused();
            }
            Action::ToggleBookmark => {
                self.toggle_bookmark_for_focused();
            }
            Action::OpenBookmarks => {
                if self.library.open && self.library.tab == LibraryTab::Bookmarks {
                    self.close_library();
                } else {
                    self.open_library(LibraryTab::Bookmarks);
                }
            }
            Action::OpenHistory => {
                if self.library.open && self.library.tab == LibraryTab::History {
                    self.close_library();
                } else {
                    self.open_library(LibraryTab::History);
                }
            }
            Action::ToggleSettings => {
                self.toggle_settings();
            }
            Action::ToggleSidebar => {
                self.toggle_sidebar_collapsed();
            }
            Action::ZoomIn | Action::ZoomOut | Action::ZoomReset => {
                if let Some(slat) = self.workspace.active_space_mut().focused_mut() {
                    let slat_id = slat.id;
                    let url = slat.url.clone();
                    let next = match action {
                        Action::ZoomIn => (slat.zoom_level + 0.5).min(3.0),
                        Action::ZoomOut => (slat.zoom_level - 0.5).max(-3.0),
                        _ => 0.0,
                    };
                    slat.zoom_level = next;
                    self.engine.send(HostMsg::SetZoom {
                        slat_id,
                        zoom_level: next,
                    });
                    if let Ok(parsed) = url::Url::parse(&url)
                        && let Some(host) = parsed.host_str()
                    {
                        let mut pref = self.store.get_site_pref(host).unwrap_or_default();
                        pref.zoom_level = next;
                        let _ = self.store.set_site_pref(host, pref);
                    }
                    self.mark_dirty();
                }
            }
            Action::ToggleShield => self.toggle_shield_for_focused(),
            Action::Quit => {
                self.flush_persistence();
                self.engine.shutdown();
            }
        }
        true
    }

    pub fn drain_engine_events(&mut self) -> bool {
        let events = self.engine.drain_events();
        if events.is_empty() {
            return false;
        }
        let now = now_epoch_secs();
        let mut changed = false;
        for ev in events {
            match ev {
                EngineMsg::Ready { .. }
                | EngineMsg::SlatCursor { .. }
                | EngineMsg::FrameAck { .. } => {}
                EngineMsg::SlatMeta {
                    slat_id,
                    url,
                    title,
                    is_loading,
                    can_go_back,
                    can_go_forward,
                } => {
                    changed = true;
                    if let Some(slat) = self.workspace.slat_mut(slat_id) {
                        if !url.is_empty() {
                            slat.url = url.clone();
                        }
                        if !title.is_empty() {
                            slat.title = title.clone();
                        }
                        slat.is_loading = is_loading;
                        slat.crashed = false;
                        slat.can_go_back = can_go_back;
                        slat.can_go_forward = can_go_forward;
                    }
                    if !is_loading && !url.is_empty() {
                        let _ = self.store.record_visit(&url, &title, now);
                        self.mark_dirty();
                    }
                }
                EngineMsg::SlatOpenRequested { url, .. } => {
                    changed = true;
                    self.open_slat(&url);
                }
                EngineMsg::SlatInputFocus { slat_id, focused } => {
                    changed = true;
                    let is_focused_slat =
                        self.workspace.active_space().focused_slat == Some(slat_id);
                    if let Some(slat) = self.workspace.slat_mut(slat_id) {
                        slat.input_focused = focused;
                    }
                    if is_focused_slat
                        && matches!(self.input_mode, InputMode::Normal | InputMode::WebInput)
                    {
                        self.input_mode = if focused {
                            InputMode::WebInput
                        } else {
                            InputMode::Normal
                        };
                    }
                }
                EngineMsg::SlatBlockedCount {
                    slat_id,
                    total_blocked,
                } => {
                    changed = true;
                    if let Some(slat) = self.workspace.slat_mut(slat_id) {
                        slat.blocked_count = total_blocked.min(u32::MAX as u64) as u32;
                    }
                }
                EngineMsg::FindResult {
                    slat_id: _,
                    count,
                    active_ordinal,
                } => {
                    changed = true;
                    self.find_bar.count = count;
                    self.find_bar.active_ordinal = active_ordinal;
                }
                EngineMsg::DownloadStarted {
                    download_id,
                    url,
                    filename,
                    total_bytes,
                } => {
                    changed = true;
                    self.downloads.push(DownloadToast {
                        download_id,
                        filename: filename.clone(),
                        url: url.clone(),
                        received_bytes: 0,
                        total_bytes,
                        done: false,
                        success: false,
                        path: None,
                        error: None,
                    });
                    self.sync_download_record(DownloadRecord {
                        download_id,
                        filename,
                        url,
                        path: None,
                        received_bytes: 0,
                        total_bytes,
                        status: DownloadStatus::InProgress,
                        error: None,
                        started_at_epoch: now_epoch_secs(),
                    });
                }
                EngineMsg::DownloadProgress {
                    download_id,
                    received_bytes,
                    total_bytes,
                } => {
                    changed = true;
                    if let Some(item) = self
                        .downloads
                        .iter_mut()
                        .find(|d| d.download_id == download_id)
                    {
                        item.received_bytes = received_bytes;
                        item.total_bytes = total_bytes;
                    }
                    if let Some(existing) = self
                        .download_history
                        .iter()
                        .find(|d| d.download_id == download_id)
                        .cloned()
                    {
                        let mut updated = existing;
                        updated.received_bytes = received_bytes;
                        updated.total_bytes = total_bytes.or(updated.total_bytes);
                        self.sync_download_record(updated);
                    }
                }
                EngineMsg::DownloadDone {
                    download_id,
                    path,
                    success,
                    error,
                } => {
                    changed = true;
                    if let Some(item) = self
                        .downloads
                        .iter_mut()
                        .find(|d| d.download_id == download_id)
                    {
                        item.done = true;
                        item.success = success;
                        item.path = Some(path.clone());
                        item.error = error.clone();
                    }
                    if let Some(existing) = self
                        .download_history
                        .iter()
                        .find(|d| d.download_id == download_id)
                        .cloned()
                    {
                        let mut updated = existing;
                        updated.path = Some(path);
                        updated.status = if success {
                            DownloadStatus::Completed
                        } else if error.as_deref() == Some("download canceled") {
                            DownloadStatus::Canceled
                        } else {
                            DownloadStatus::Failed
                        };
                        updated.error = error;
                        if success && let Some(total) = updated.total_bytes {
                            updated.received_bytes = updated.received_bytes.max(total);
                        }
                        self.sync_download_record(updated);
                    }
                }
                EngineMsg::SlatCrashed { slat_id } => {
                    changed = true;
                    if let Some(slat) = self.workspace.slat_mut(slat_id) {
                        slat.crashed = true;
                        slat.is_loading = false;
                    }
                }
                EngineMsg::HintsScanned { slat_id, hints } => {
                    changed = true;
                    if self.workspace.active_space().focused_slat == Some(slat_id)
                        && self.input_mode == InputMode::Hint
                    {
                        self.hint_session =
                            Some(HintSession::new(hints, self.hint_new_slat_pending));
                    }
                }
                EngineMsg::LoginFormDetected {
                    slat_id,
                    frame_id,
                    origin,
                    has_username,
                    has_password,
                    is_new_password,
                } => {
                    changed = true;
                    self.login_forms.insert(
                        slat_id,
                        LoginFormContext {
                            frame_id,
                            origin,
                            has_username,
                            has_password,
                            is_new_password,
                        },
                    );
                }
                EngineMsg::LoginSubmitted {
                    slat_id,
                    origin,
                    url,
                    title,
                    username,
                    password,
                } => {
                    changed = true;
                    self.check_submitted_login(slat_id, origin, url, title, username, password);
                }
                EngineMsg::PasskeyCapabilitiesRequested {
                    slat_id,
                    request_id,
                    origin,
                } => {
                    changed = true;
                    let ready = matches!(
                        self.vault_status,
                        VaultStatus::Ready | VaultStatus::Locked { .. }
                    ) && is_eligible_origin(&origin);
                    self.engine.send(HostMsg::PasskeyReply {
                        slat_id,
                        request_id,
                        reply: PasskeyReplyPayload::Capabilities { ready },
                    });
                }
                EngineMsg::PasskeyCreateRequested {
                    slat_id,
                    request_id,
                    origin,
                    rp_id,
                    challenge,
                    user_id,
                    user_name,
                    user_display_name,
                    algorithms,
                    exclude,
                    user_verification,
                    attachment,
                    attestation,
                    has_unsupported_extensions,
                } => {
                    changed = true;
                    self.handle_passkey_create_request(
                        slat_id,
                        request_id,
                        origin,
                        rp_id,
                        challenge,
                        user_id,
                        user_name,
                        user_display_name,
                        algorithms,
                        exclude,
                        user_verification,
                        attachment,
                        attestation,
                        has_unsupported_extensions,
                    );
                }
                EngineMsg::PasskeyGetRequested {
                    slat_id,
                    request_id,
                    origin,
                    rp_id,
                    challenge,
                    allow,
                    user_verification,
                    mediation,
                    has_unsupported_extensions,
                } => {
                    changed = true;
                    self.handle_passkey_get_request(
                        slat_id,
                        request_id,
                        origin,
                        rp_id,
                        challenge,
                        allow,
                        user_verification,
                        mediation,
                        has_unsupported_extensions,
                    );
                }
                EngineMsg::PasskeyCancelled {
                    slat_id,
                    request_id,
                } => {
                    changed = true;
                    self.handle_passkey_cancelled(slat_id, request_id);
                }
                EngineMsg::ContextMenuRequested(ctx) => {
                    changed = true;
                    self.open_context_menu(ctx);
                }
            }
        }
        changed
    }

    fn authoritative_form_context(&self, slat_id: SlatId) -> (String, String) {
        if let Some(ctx) = self.login_forms.get(&slat_id) {
            return (ctx.frame_id.clone(), ctx.origin.clone());
        }
        let origin = self
            .workspace
            .slat(slat_id)
            .and_then(|(_, s)| validate_eligible_url(&s.url).ok())
            .map(|o| o.as_str().to_string())
            .unwrap_or_default();
        (String::new(), origin)
    }

    pub fn open_deadbolt_picker(&mut self) {
        let Some(slat_id) = self.workspace.active_space().focused_slat else {
            return;
        };
        self.close_all_overlays();
        let (frame_id, origin) = self.authoritative_form_context(slat_id);
        self.deadbolt_picker = DeadboltPickerState {
            open: true,
            slat_id: Some(slat_id),
            frame_id,
            origin: origin.clone(),
            logins: Vec::new(),
            selected: 0,
            loading: false,
            error: None,
            generated_preview: None,
        };
        self.input_mode = InputMode::DeadboltPicker;
        self.vault_status = self.deadbolt.status();
        if self.vault_status == VaultStatus::Ready && !origin.is_empty() {
            self.load_deadbolt_logins(origin);
        }
    }

    pub fn close_deadbolt_picker(&mut self) {
        self.deadbolt_picker.open = false;
        if self.input_mode == InputMode::DeadboltPicker {
            self.input_mode = InputMode::Normal;
        }
    }

    pub fn open_help(&mut self) {
        self.close_all_overlays();
        self.help_open = true;
        self.input_mode = InputMode::Help;
    }

    fn effective_rp_id(origin: &str, rp_id: Option<&str>) -> String {
        if let Some(rp) = rp_id.map(str::trim).filter(|s| !s.is_empty()) {
            return rp.to_ascii_lowercase();
        }
        url::Url::parse(origin)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
            .unwrap_or_else(|| origin.to_string())
    }

    fn filter_passkeys_by_allow(
        passkeys: Vec<PasskeySummary>,
        allow: Option<&[Option<String>]>,
    ) -> Vec<PasskeySummary> {
        let Some(allow_list) = allow else {
            return passkeys;
        };
        if allow_list.is_empty() {
            return passkeys;
        }
        let ids: Vec<&str> = allow_list.iter().filter_map(|id| id.as_deref()).collect();
        if ids.is_empty() {
            return Vec::new();
        }
        passkeys
            .into_iter()
            .filter(|pk| ids.iter().any(|allowed| *allowed == pk.credential_id))
            .collect()
    }

    fn abort_active_passkey_task(&mut self, expected_request_id: Option<u64>) {
        let should_abort = match (&self.active_passkey_task, expected_request_id) {
            (Some((req_id, _)), Some(expected)) => *req_id == expected,
            (Some(_), None) => true,
            (None, _) => false,
        };
        if should_abort && let Some((_, handle)) = self.active_passkey_task.take() {
            handle.abort();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_passkey_create_request(
        &mut self,
        slat_id: SlatId,
        request_id: u64,
        origin: String,
        rp_id: Option<String>,
        challenge: String,
        user_id: String,
        user_name: String,
        user_display_name: String,
        algorithms: Option<Vec<Option<i32>>>,
        exclude: Vec<String>,
        user_verification: Option<String>,
        attachment: Option<String>,
        _attestation: Option<String>,
        has_unsupported_extensions: bool,
    ) {
        let alg_ok = match &algorithms {
            Some(list) if !list.is_empty() => list.contains(&Some(-7)),
            _ => true,
        };
        let attach_ok = !attachment
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case("cross-platform"));
        if !is_eligible_origin(&origin)
            || challenge.is_empty()
            || user_id.is_empty()
            || has_unsupported_extensions
            || !alg_ok
            || !attach_ok
        {
            self.engine.send(HostMsg::PasskeyReply {
                slat_id,
                request_id,
                reply: PasskeyReplyPayload::Fallback,
            });
            return;
        }

        if self.passkey_prompt.open {
            self.engine.send(HostMsg::PasskeyReply {
                slat_id,
                request_id,
                reply: PasskeyReplyPayload::Error {
                    name: "NotAllowedError".to_string(),
                    message: "Another passkey prompt is already active.".to_string(),
                },
            });
            return;
        }

        self.vault_status = self.deadbolt.status();
        if matches!(
            self.vault_status,
            VaultStatus::NotRunning | VaultStatus::ProtocolMismatch { .. }
        ) {
            self.engine.send(HostMsg::PasskeyReply {
                slat_id,
                request_id,
                reply: PasskeyReplyPayload::Fallback,
            });
            return;
        }

        self.close_all_overlays();

        let effective_rp_id = Self::effective_rp_id(&origin, rp_id.as_deref());
        let verify = PasskeyVerify::from_webauthn_str(user_verification.as_deref());
        self.passkey_prompt = PasskeyPromptState {
            open: true,
            slat_id: Some(slat_id),
            request_id,
            origin: origin.clone(),
            rp_id: rp_id.clone(),
            effective_rp_id,
            challenge,
            verify,
            selected: 0,
            loading: self.vault_status == VaultStatus::Ready,
            busy: false,
            can_verify: true,
            error: None,
            kind: PasskeyPromptKind::Create {
                user_id,
                user_name,
                user_display_name,
                exclude,
            },
        };
        self.input_mode = InputMode::PasskeyPrompt;

        if self.vault_status == VaultStatus::Ready {
            self.load_passkeys_for_prompt(slat_id, request_id, origin, rp_id, false);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_passkey_get_request(
        &mut self,
        slat_id: SlatId,
        request_id: u64,
        origin: String,
        rp_id: Option<String>,
        challenge: String,
        allow: Option<Vec<Option<String>>>,
        user_verification: Option<String>,
        mediation: Option<String>,
        has_unsupported_extensions: bool,
    ) {
        if !is_eligible_origin(&origin) || challenge.is_empty() || has_unsupported_extensions {
            self.engine.send(HostMsg::PasskeyReply {
                slat_id,
                request_id,
                reply: PasskeyReplyPayload::Fallback,
            });
            return;
        }

        let is_conditional = mediation
            .as_deref()
            .is_some_and(|m| m.eq_ignore_ascii_case("conditional"));
        let effective_rp_id = Self::effective_rp_id(&origin, rp_id.as_deref());
        let verify = PasskeyVerify::from_webauthn_str(user_verification.as_deref());
        self.vault_status = self.deadbolt.status();

        if is_conditional {
            self.conditional_passkeys.insert(
                slat_id,
                PendingConditionalPasskey {
                    slat_id,
                    request_id,
                    origin: origin.clone(),
                    rp_id: rp_id.clone(),
                    effective_rp_id,
                    challenge,
                    allow,
                    verify,
                    passkeys: Vec::new(),
                    loaded: false,
                },
            );
            if self.vault_status == VaultStatus::Ready {
                self.load_passkeys_for_prompt(slat_id, request_id, origin, rp_id, true);
            }
            return;
        }

        if self.passkey_prompt.open {
            self.engine.send(HostMsg::PasskeyReply {
                slat_id,
                request_id,
                reply: PasskeyReplyPayload::Error {
                    name: "NotAllowedError".to_string(),
                    message: "Another passkey prompt is already active.".to_string(),
                },
            });
            return;
        }

        if matches!(
            self.vault_status,
            VaultStatus::NotRunning | VaultStatus::ProtocolMismatch { .. }
        ) {
            self.engine.send(HostMsg::PasskeyReply {
                slat_id,
                request_id,
                reply: PasskeyReplyPayload::Fallback,
            });
            return;
        }

        self.close_all_overlays();

        self.passkey_prompt = PasskeyPromptState {
            open: true,
            slat_id: Some(slat_id),
            request_id,
            origin: origin.clone(),
            rp_id: rp_id.clone(),
            effective_rp_id,
            challenge,
            verify,
            selected: 0,
            loading: self.vault_status == VaultStatus::Ready,
            busy: false,
            can_verify: true,
            error: None,
            kind: PasskeyPromptKind::Get {
                allow,
                passkeys: Vec::new(),
            },
        };
        self.input_mode = InputMode::PasskeyPrompt;

        if self.vault_status == VaultStatus::Ready {
            self.load_passkeys_for_prompt(slat_id, request_id, origin, rp_id, false);
        }
    }

    fn handle_passkey_cancelled(&mut self, slat_id: SlatId, request_id: u64) {
        if self
            .conditional_passkeys
            .get(&slat_id)
            .is_some_and(|c| c.request_id == request_id)
        {
            self.conditional_passkeys.remove(&slat_id);
        }
        if self.passkey_prompt.open
            && self.passkey_prompt.slat_id == Some(slat_id)
            && self.passkey_prompt.request_id == request_id
        {
            self.abort_active_passkey_task(Some(request_id));
            self.passkey_prompt.open = false;
            self.passkey_prompt.busy = false;
            if self.input_mode == InputMode::PasskeyPrompt {
                self.input_mode = InputMode::Normal;
            }
        }
    }

    fn load_passkeys_for_prompt(
        &mut self,
        slat_id: SlatId,
        request_id: u64,
        origin: String,
        rp_id: Option<String>,
        conditional: bool,
    ) {
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        self.rt.spawn(async move {
            let result = backend.list_passkeys(&origin, rp_id.as_deref()).await;
            let _ = tx.send(DeadboltUiEvent::PasskeysListed {
                request_id,
                conditional,
                slat_id,
                result,
            });
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
    }

    pub fn confirm_passkey_prompt(&mut self) {
        if !self.passkey_prompt.open || self.passkey_prompt.busy {
            return;
        }
        match self.vault_status {
            VaultStatus::Locked { .. } => {
                self.trigger_deadbolt_unlock();
            }
            VaultStatus::Ready => match &self.passkey_prompt.kind {
                PasskeyPromptKind::Create { .. } => self.trigger_passkey_create(),
                PasskeyPromptKind::Get { passkeys, .. } => {
                    if let Some(pk) = passkeys.get(self.passkey_prompt.selected) {
                        let pk_ref = pk.passkey_ref.clone();
                        self.trigger_passkey_get_ref(&pk_ref);
                    }
                }
            },
            _ => self.fallback_passkey_prompt(),
        }
    }

    pub fn cancel_passkey_prompt(&mut self) {
        if !self.passkey_prompt.open {
            return;
        }
        let req_id = self.passkey_prompt.request_id;
        let slat_id = self.passkey_prompt.slat_id;
        self.abort_active_passkey_task(Some(req_id));
        self.passkey_prompt.open = false;
        self.passkey_prompt.busy = false;
        if self.input_mode == InputMode::PasskeyPrompt {
            self.input_mode = InputMode::Normal;
        }
        if let Some(sid) = slat_id {
            self.engine.send(HostMsg::PasskeyReply {
                slat_id: sid,
                request_id: req_id,
                reply: PasskeyReplyPayload::Error {
                    name: "NotAllowedError".to_string(),
                    message: "The operation was cancelled by the user.".to_string(),
                },
            });
        }
    }

    pub fn fallback_passkey_prompt(&mut self) {
        if !self.passkey_prompt.open {
            return;
        }
        let req_id = self.passkey_prompt.request_id;
        let slat_id = self.passkey_prompt.slat_id;
        self.abort_active_passkey_task(Some(req_id));
        self.passkey_prompt.open = false;
        self.passkey_prompt.busy = false;
        if self.input_mode == InputMode::PasskeyPrompt {
            self.input_mode = InputMode::Normal;
        }
        if let Some(sid) = slat_id {
            self.engine.send(HostMsg::PasskeyReply {
                slat_id: sid,
                request_id: req_id,
                reply: PasskeyReplyPayload::Fallback,
            });
        }
    }

    pub fn trigger_passkey_create(&mut self) {
        if !self.passkey_prompt.open || self.passkey_prompt.busy {
            return;
        }
        let Some(slat_id) = self.passkey_prompt.slat_id else {
            return;
        };
        let (user_id, user_name, user_display_name, exclude) = match &self.passkey_prompt.kind {
            PasskeyPromptKind::Create {
                user_id,
                user_name,
                user_display_name,
                exclude,
            } => (
                user_id.clone(),
                user_name.clone(),
                user_display_name.clone(),
                exclude.clone(),
            ),
            PasskeyPromptKind::Get { .. } => return,
        };

        let request_id = self.passkey_prompt.request_id;
        self.abort_active_passkey_task(None);
        self.passkey_prompt.busy = true;
        self.passkey_prompt.error = None;

        let params = PasskeyCreateParams {
            origin: self.passkey_prompt.origin.clone(),
            rp_id: self.passkey_prompt.rp_id.clone(),
            challenge: self.passkey_prompt.challenge.clone(),
            user_id,
            user_name,
            user_display_name,
            exclude,
            verify: self.passkey_prompt.verify,
        };
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        let handle = self.rt.spawn(async move {
            let result = backend.create_passkey(params).await;
            let _ = tx.send(DeadboltUiEvent::PasskeyCreated {
                slat_id,
                request_id,
                result,
            });
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
        self.active_passkey_task = Some((request_id, handle));
    }

    pub fn trigger_passkey_get_ref(&mut self, passkey_ref: &str) {
        if !self.passkey_prompt.open || self.passkey_prompt.busy {
            return;
        }
        let Some(slat_id) = self.passkey_prompt.slat_id else {
            return;
        };
        let request_id = self.passkey_prompt.request_id;
        self.abort_active_passkey_task(None);
        self.passkey_prompt.busy = true;
        self.passkey_prompt.error = None;

        let params = PasskeyGetParams {
            origin: self.passkey_prompt.origin.clone(),
            rp_id: self.passkey_prompt.rp_id.clone(),
            passkey_ref: passkey_ref.to_string(),
            challenge: self.passkey_prompt.challenge.clone(),
            verify: self.passkey_prompt.verify,
        };
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        let handle = self.rt.spawn(async move {
            let result = backend.get_passkey(params).await;
            let _ = tx.send(DeadboltUiEvent::PasskeyAssertion {
                slat_id,
                request_id,
                conditional: false,
                result,
            });
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
        self.active_passkey_task = Some((request_id, handle));
    }

    pub fn trigger_conditional_passkey_fill(&mut self, passkey_ref: &str) {
        let Some(slat_id) = self.deadbolt_picker.slat_id else {
            return;
        };
        let Some(cond) = self.conditional_passkeys.get(&slat_id).cloned() else {
            return;
        };
        self.abort_active_passkey_task(None);
        let params = PasskeyGetParams {
            origin: cond.origin,
            rp_id: cond.rp_id,
            passkey_ref: passkey_ref.to_string(),
            challenge: cond.challenge,
            verify: cond.verify,
        };
        let request_id = cond.request_id;
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        let handle = self.rt.spawn(async move {
            let result = backend.get_passkey(params).await;
            let _ = tx.send(DeadboltUiEvent::PasskeyAssertion {
                slat_id,
                request_id,
                conditional: true,
                result,
            });
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
        self.active_passkey_task = Some((request_id, handle));
    }

    pub fn close_help(&mut self) {
        self.help_open = false;
        if self.input_mode == InputMode::Help {
            self.input_mode = InputMode::Normal;
        }
    }

    pub fn toggle_help(&mut self) {
        if self.help_open {
            self.close_help();
        } else {
            self.open_help();
        }
    }

    fn sync_settings_inputs(&mut self) {
        self.settings.search_engine_input = TextEdit::new(&self.config.search_engine_url);
        self.settings.new_slat_url_input = TextEdit::new(&self.config.default_new_slat_url);
        let widevine = self
            .config
            .widevine_cdm_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        self.settings.widevine_path_input = TextEdit::new(&widevine);
    }

    pub fn open_settings(&mut self) {
        self.close_all_overlays();
        self.settings.open = true;
        self.settings.feedback = None;
        self.sync_settings_inputs();
        self.vault_status = self.deadbolt.status();
        self.input_mode = InputMode::Settings;
    }

    pub fn close_settings(&mut self) {
        self.settings.open = false;
        self.settings.recording_action = None;
        if self.input_mode == InputMode::Settings {
            self.input_mode = InputMode::Normal;
        }
    }

    pub fn toggle_settings(&mut self) {
        if self.settings.open {
            self.close_settings();
        } else {
            self.open_settings();
        }
    }

    pub fn open_settings_tab(&mut self, tab: SettingsTab) {
        self.open_settings();
        self.set_settings_tab(tab);
    }

    pub fn set_settings_tab(&mut self, tab: SettingsTab) {
        self.settings.tab = tab;
        self.settings.recording_action = None;
        if tab == SettingsTab::Deadbolt {
            self.vault_status = self.deadbolt.status();
        }
    }

    pub fn start_recording_keybinding(&mut self, action_id: &'static str) {
        if self.settings.recording_action == Some(action_id) {
            self.cancel_recording_keybinding();
            return;
        }
        self.settings.recording_action = Some(action_id);
        let label = KeymapOverrides::spec_by_id(action_id)
            .map(|s| s.label)
            .unwrap_or(action_id);
        self.settings.feedback = Some(format!("Press a key for \"{label}\" (Esc to cancel)"));
    }

    pub fn cancel_recording_keybinding(&mut self) {
        self.settings.recording_action = None;
        self.settings.feedback = Some("Keybinding recording cancelled".to_string());
    }

    pub fn record_keybinding_event(&mut self, ev: &KeyEvent) -> bool {
        let Some(action_id) = self.settings.recording_action else {
            return false;
        };
        if matches!(ev.key, Key::Escape) && !ev.mods.cmd && !ev.mods.alt && !ev.mods.ctrl {
            self.cancel_recording_keybinding();
            return true;
        }
        let stroke = rune_key_to_stroke(ev);
        let canonical = match KeymapOverrides::validate_stroke(&stroke) {
            Ok(key) => key,
            Err(reason) => {
                self.settings.recording_action = None;
                self.settings.feedback = Some(reason.to_string());
                return true;
            }
        };
        match self.config.keybindings.set_binding(action_id, &canonical) {
            Ok(replaced) => {
                self.settings.recording_action = None;
                self.key_router
                    .set_overrides(self.config.keybindings.clone());
                let display = KeymapOverrides::format_chord(&canonical);
                let msg = match replaced {
                    Some(prev) => format!("Bound {display} (reassigned from {prev})"),
                    None => format!("Bound {display}"),
                };
                self.persist_config(&msg);
            }
            Err(err) => {
                self.settings.recording_action = None;
                self.settings.feedback = Some(err.to_string());
            }
        }
        true
    }

    pub fn reset_keybinding(&mut self, action_id: &'static str) {
        self.settings.recording_action = None;
        self.config.keybindings.reset_binding(action_id);
        self.key_router
            .set_overrides(self.config.keybindings.clone());
        self.persist_config("Reset shortcut to default");
    }

    pub fn reset_all_keybindings(&mut self) {
        self.settings.recording_action = None;
        self.config.keybindings.reset_all();
        self.key_router
            .set_overrides(self.config.keybindings.clone());
        self.persist_config("Reset all shortcuts to defaults");
    }

    pub fn sync_space_manager_inputs(&mut self) {
        let selected_id = self
            .space_manager
            .selected_space
            .filter(|id| self.workspace.space(*id).is_some())
            .unwrap_or(self.workspace.active_space);
        self.space_manager.selected_space = Some(selected_id);
        let space = self
            .workspace
            .space(selected_id)
            .unwrap_or_else(|| self.workspace.active_space());
        self.space_manager.name_input = TextEdit::new(&space.name);
        match &space.container {
            SpaceContainer::Shared => {
                self.space_manager.container_isolated = false;
                self.space_manager.container_input = TextEdit::new("");
            }
            SpaceContainer::Isolated(id) => {
                self.space_manager.container_isolated = true;
                self.space_manager.container_input = TextEdit::new(id);
            }
        }
    }

    pub fn open_space_manager(&mut self, space_id: Option<SpaceId>) {
        self.close_all_overlays();
        self.space_manager.open = true;
        self.space_manager.mode = SpaceManagerMode::Manage;
        self.space_manager.selected_space = space_id.or(Some(self.workspace.active_space));
        self.space_manager.confirm_delete = false;
        self.space_manager.feedback = None;
        self.sync_space_manager_inputs();
        self.input_mode = InputMode::SpaceManager;
    }

    pub fn open_new_space_modal(&mut self) {
        self.open_space_manager(None);
        self.set_space_manager_mode(SpaceManagerMode::Create);
    }

    pub fn close_space_manager(&mut self) {
        self.space_manager.open = false;
        self.space_manager.confirm_delete = false;
        if self.input_mode == InputMode::SpaceManager {
            self.input_mode = InputMode::Normal;
        }
    }

    pub fn set_space_manager_mode(&mut self, mode: SpaceManagerMode) {
        self.space_manager.mode = mode;
        self.space_manager.confirm_delete = false;
        self.space_manager.feedback = None;
        if mode == SpaceManagerMode::Create {
            self.space_manager.new_name_input = TextEdit::new("");
            self.space_manager.new_container_isolated = false;
            self.space_manager.new_container_input = TextEdit::new("");
        } else {
            self.sync_space_manager_inputs();
        }
    }

    pub fn select_space_in_manager(&mut self, id: SpaceId) {
        if self.workspace.space(id).is_some() {
            self.space_manager.selected_space = Some(id);
            self.space_manager.confirm_delete = false;
            self.space_manager.feedback = None;
            self.sync_space_manager_inputs();
        }
    }

    pub fn create_space_with_container(
        &mut self,
        name: &str,
        container: SpaceContainer,
    ) -> SpaceId {
        let trimmed = name.trim();
        let label = if trimmed.is_empty() { "Space" } else { trimmed };
        let sid = self.workspace.create_space(label);
        if container != SpaceContainer::Shared {
            self.workspace.set_space_container(sid, container);
        }
        let default_url = self.config.default_new_slat_url.clone();
        self.open_slat(&default_url);
        sid
    }

    pub fn submit_new_space_from_manager(&mut self) {
        let trimmed_name = self.space_manager.new_name_input.text.trim().to_string();
        let label = if trimmed_name.is_empty() {
            "Space".to_string()
        } else {
            trimmed_name
        };
        let container = if self.space_manager.new_container_isolated {
            let explicit = self.space_manager.new_container_input.text.trim();
            let raw = if explicit.is_empty() {
                label.as_str()
            } else {
                explicit
            };
            match SpaceContainer::normalize_id(raw) {
                Some(id) => SpaceContainer::Isolated(id),
                None => {
                    self.space_manager.feedback =
                        Some("Container ID needs letters or digits".to_string());
                    return;
                }
            }
        } else {
            SpaceContainer::Shared
        };
        let sid = self.create_space_with_container(&label, container);
        self.space_manager.selected_space = Some(sid);
        self.space_manager.mode = SpaceManagerMode::Manage;
        self.space_manager.feedback = Some(format!("Created Space \"{label}\""));
        self.sync_space_manager_inputs();
    }

    pub fn set_space_container_by_id(
        &mut self,
        space_id: SpaceId,
        container: SpaceContainer,
    ) -> bool {
        if !self.workspace.set_space_container(space_id, container) {
            return false;
        }
        let recreate: Vec<(SlatId, String)> = self
            .workspace
            .space(space_id)
            .map(|sp| {
                sp.slats
                    .iter()
                    .filter(|s| self.created_slats.contains_key(&s.id))
                    .map(|s| (s.id, s.url.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let (vw, vh, scale) = self.last_viewport;
        for (slat_id, url) in recreate {
            self.engine.send(HostMsg::CloseSlat { slat_id });
            self.created_slats.remove(&slat_id);
            self.create_slat_in_engine(slat_id, &url, vw, vh, scale);
        }
        self.sync_visibility(vw, vh, scale);
        self.mark_dirty();
        true
    }

    pub fn save_selected_space_from_manager(&mut self) {
        let Some(sid) = self
            .space_manager
            .selected_space
            .filter(|id| self.workspace.space(*id).is_some())
            .or(Some(self.workspace.active_space))
        else {
            return;
        };
        let Some(current_name) = self.workspace.space(sid).map(|s| s.name.clone()) else {
            return;
        };
        let next_name = self.space_manager.name_input.text.trim().to_string();
        let mut renamed = false;
        if !next_name.is_empty() && next_name != current_name {
            renamed = self.workspace.rename_space(sid, &next_name);
        } else if next_name.is_empty() {
            self.space_manager.feedback = Some("Space name cannot be empty".to_string());
            return;
        }

        let effective_name = self
            .workspace
            .space(sid)
            .map(|s| s.name.as_str())
            .unwrap_or(current_name.as_str());
        let next_container = if self.space_manager.container_isolated {
            let explicit = self.space_manager.container_input.text.trim();
            let raw = if explicit.is_empty() {
                effective_name
            } else {
                explicit
            };
            match SpaceContainer::normalize_id(raw) {
                Some(id) => SpaceContainer::Isolated(id),
                None => {
                    self.space_manager.feedback =
                        Some("Container ID needs letters or digits".to_string());
                    return;
                }
            }
        } else {
            SpaceContainer::Shared
        };
        let container_changed = self.set_space_container_by_id(sid, next_container);
        if renamed {
            self.mark_dirty();
        }
        self.space_manager.feedback = Some(if renamed && container_changed {
            "Saved Space name and container".to_string()
        } else if container_changed {
            "Updated Space container".to_string()
        } else if renamed {
            "Renamed Space".to_string()
        } else {
            "No changes to save".to_string()
        });
        self.sync_space_manager_inputs();
    }

    pub fn reorder_space_delta(&mut self, id: SpaceId, delta: i32) -> bool {
        let prev = self.workspace.spaces.iter().position(|s| s.id == id);
        if let Some(next) = self.workspace.move_space_delta(id, delta)
            && Some(next) != prev
        {
            self.space_manager.feedback = Some("Updated Space order".to_string());
            self.mark_dirty();
            return true;
        }
        false
    }

    pub fn delete_space_by_id(&mut self, id: SpaceId) -> bool {
        let slat_ids: Vec<SlatId> = self
            .workspace
            .space(id)
            .map(|sp| sp.slats.iter().map(|s| s.id).collect())
            .unwrap_or_default();
        if !self.workspace.delete_space(id) {
            self.space_manager.feedback = Some("Cannot delete the last Space".to_string());
            return false;
        }
        for slat_id in slat_ids {
            self.conditional_passkeys.remove(&slat_id);
            if let Some(dt_id) = self.devtools_by_target.remove(&slat_id) {
                self.engine.unregister_surface(dt_id);
                self.surfaces.remove(&dt_id);
                self.created_slats.remove(&dt_id);
                self.visibility_cache.remove(&dt_id);
            }
            if let Some(target_id) = self.devtools_target_for(slat_id) {
                self.devtools_by_target.remove(&target_id);
            }
            if self.context_menu.open && self.context_menu.slat_id == Some(slat_id) {
                self.close_context_menu();
            }
            if self.passkey_prompt.open && self.passkey_prompt.slat_id == Some(slat_id) {
                let req_id = self.passkey_prompt.request_id;
                self.abort_active_passkey_task(Some(req_id));
                self.passkey_prompt.open = false;
                if self.input_mode == InputMode::PasskeyPrompt {
                    self.input_mode = InputMode::Normal;
                }
            }
            if self.created_slats.remove(&slat_id).is_some() {
                self.engine.send(HostMsg::CloseSlat { slat_id });
                self.engine.unregister_surface(slat_id);
            }
            self.surfaces.remove(&slat_id);
            self.visibility_cache.remove(&slat_id);
            self.login_forms.remove(&slat_id);
            if self
                .save_banner
                .as_ref()
                .is_some_and(|b| b.slat_id == slat_id)
            {
                self.save_banner = None;
            }
        }
        self.target_strip_scroll_x = self.workspace.active_space().strip_scroll_x;
        let (vw, vh, scale) = self.last_viewport;
        self.reframe_strip_to_focused();
        self.sync_visibility(vw, vh, scale);
        self.mark_dirty();

        self.space_manager.confirm_delete = false;
        self.space_manager.selected_space = Some(self.workspace.active_space);
        self.space_manager.feedback = Some("Deleted Space".to_string());
        self.sync_space_manager_inputs();
        true
    }

    pub fn move_focused_slat_to_space(&mut self, target_space_id: SpaceId) -> bool {
        let active_id = self.workspace.active_space;
        if target_space_id == active_id {
            return false;
        }
        let Some(slat_id) = self.workspace.active_space().focused_slat else {
            return false;
        };
        let src_container = self.workspace.space(active_id).map(|s| s.container.clone());
        let dst_container = self
            .workspace
            .space(target_space_id)
            .map(|s| s.container.clone());
        let slat_url = self.workspace.slat(slat_id).map(|(_, s)| s.url.clone());

        if !self.workspace.move_slat_to_space(slat_id, target_space_id) {
            return false;
        }
        let (vw, vh, scale) = self.last_viewport;
        if src_container != dst_container && self.created_slats.contains_key(&slat_id) {
            self.engine.send(HostMsg::CloseSlat { slat_id });
            self.created_slats.remove(&slat_id);
            if let Some(url) = slat_url {
                self.create_slat_in_engine(slat_id, &url, vw, vh, scale);
            }
        }
        self.reframe_strip_to_focused();
        self.sync_visibility(vw, vh, scale);
        self.mark_dirty();

        let target_name = self
            .workspace
            .space(target_space_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Space".to_string());
        self.space_manager.feedback = Some(format!("Moved focused Slat to \"{target_name}\""));
        true
    }

    pub fn open_context_menu(&mut self, ctx: ContextMenuContext) {
        self.close_all_overlays();

        if self
            .workspace
            .active_space()
            .slats
            .iter()
            .any(|s| s.id == ctx.slat_id)
        {
            self.focus_slat(ctx.slat_id);
        }

        let (vw, vh, _scale) = self.last_viewport;
        let (left_offset, top_offset) = self.active_rail_insets(vw + SIDEBAR_WIDTH_EXPANDED);
        let (rects, _) = self.active_layout_rects(vw, vh);
        let slat_rect = rects.into_iter().find(|r| r.slat_id == ctx.slat_id);
        let (anchor_x, anchor_y) = match slat_rect {
            Some(r) => (
                left_offset + r.x + ctx.x,
                top_offset + r.y + SLAT_HEADER_HEIGHT + ctx.y,
            ),
            None => (left_offset + ctx.x, top_offset + SLAT_HEADER_HEIGHT + ctx.y),
        };
        let fallback_url = self.workspace.slat(ctx.slat_id).map(|(_, s)| s.url.clone());
        let entries = context_menu::build_entries(&ctx, fallback_url.as_deref());
        if entries.is_empty() {
            return;
        }
        self.context_menu = ContextMenuState {
            open: true,
            slat_id: Some(ctx.slat_id),
            anchor_x,
            anchor_y,
            entries,
            selected: 0,
        };
        self.input_mode = InputMode::ContextMenu;
    }

    pub fn close_context_menu(&mut self) {
        self.context_menu.open = false;
        if self.input_mode == InputMode::ContextMenu {
            self.input_mode = InputMode::Normal;
        }
    }

    pub fn execute_context_menu_action(&mut self, action: ContextMenuAction, tx: Option<&mut Tx>) {
        let target_slat = self
            .context_menu
            .slat_id
            .or(self.workspace.active_space().focused_slat);
        self.close_context_menu();

        match action {
            ContextMenuAction::OpenLinkNewSlat(url) | ContextMenuAction::OpenImageNewSlat(url) => {
                self.open_slat(&url);
            }
            ContextMenuAction::CopyText(value)
            | ContextMenuAction::CopyImageUrl(value)
            | ContextMenuAction::CopyPageUrl(value) => {
                if let Some(tx) = tx {
                    tx.copy(&value);
                }
                self.last_clipboard_copy = Some(value);
                self.status_notice = Some("Copied to clipboard".to_string());
            }
            ContextMenuAction::Edit(command) => {
                if let Some(slat_id) = target_slat {
                    self.engine.send(HostMsg::EditAction { slat_id, command });
                }
            }
            ContextMenuAction::SearchSelection(query) => {
                if let ResolvedInput::Navigate(url) =
                    resolve_omnibar_input(&query, &self.config.search_engine_url)
                {
                    self.open_slat(&url);
                }
            }
            ContextMenuAction::AutofillDeadbolt => {
                self.open_deadbolt_picker();
            }
            ContextMenuAction::GoBack => {
                if let Some(slat_id) = target_slat {
                    self.engine.send(HostMsg::GoBack { slat_id });
                }
            }
            ContextMenuAction::GoForward => {
                if let Some(slat_id) = target_slat {
                    self.engine.send(HostMsg::GoForward { slat_id });
                }
            }
            ContextMenuAction::Reload => {
                if let Some(slat_id) = target_slat {
                    self.engine.send(HostMsg::Reload { slat_id });
                }
            }
            ContextMenuAction::InspectElement { x, y } => {
                if let Some(slat_id) = target_slat {
                    self.inspect_element_at(slat_id, x as f32, y as f32);
                }
            }
        }
    }

    pub fn is_devtools_open_for(&self, target_slat_id: SlatId) -> bool {
        self.devtools_by_target
            .get(&target_slat_id)
            .is_some_and(|dt_id| self.workspace.slat(*dt_id).is_some())
    }

    pub fn devtools_target_for(&self, dt_slat_id: SlatId) -> Option<SlatId> {
        self.devtools_by_target
            .iter()
            .find_map(|(target, dt)| (*dt == dt_slat_id).then_some(*target))
    }

    fn close_devtools_for_target(&mut self, target_slat_id: SlatId) {
        self.engine.send(HostMsg::CloseDevTools {
            slat_id: target_slat_id,
        });
        if let Some(dt_id) = self.devtools_by_target.remove(&target_slat_id) {
            self.workspace.close_slat(dt_id);
            self.engine.unregister_surface(dt_id);
            self.surfaces.remove(&dt_id);
            self.created_slats.remove(&dt_id);
            self.visibility_cache.remove(&dt_id);
            let (vw, vh, scale) = self.last_viewport;
            self.reframe_strip_to_focused();
            self.sync_visibility(vw, vh, scale);
            self.mark_dirty();
        }
    }

    pub fn open_or_inspect_devtools(
        &mut self,
        target_slat_id: SlatId,
        inspect_x: Option<f32>,
        inspect_y: Option<f32>,
    ) {
        let (vw, vh, scale) = self.last_viewport;
        let dt_id = if let Some(&existing) = self.devtools_by_target.get(&target_slat_id)
            && self.workspace.slat(existing).is_some()
        {
            self.focus_slat(existing);
            existing
        } else {
            let new_id = self
                .workspace
                .open_slat_adjacent(None, "devtools://inspector", true);
            if let Some(slat) = self.workspace.slat_mut(new_id) {
                slat.title = "DevTools".to_string();
            }
            let surf = self.engine.surface_for(new_id);
            self.surfaces.insert(new_id, surf);
            self.created_slats.insert(new_id, true);
            self.devtools_by_target.insert(target_slat_id, new_id);
            new_id
        };

        self.reframe_strip_to_focused();
        let (rects, _) = self.active_layout_rects(vw, vh);
        let (width_pt, height_pt) = rects
            .iter()
            .find(|r| r.slat_id == dt_id)
            .map(|r| (r.width.max(1.0), (r.height - SLAT_HEADER_HEIGHT).max(1.0)))
            .unwrap_or((vw.max(1.0), (vh - SLAT_HEADER_HEIGHT).max(1.0)));

        self.engine.send(HostMsg::OpenDevTools {
            slat_id: target_slat_id,
            devtools_slat_id: dt_id,
            width_pt,
            height_pt,
            scale,
            inspect_x,
            inspect_y,
        });
        self.sync_visibility(vw, vh, scale);
        self.mark_dirty();
    }

    pub fn toggle_devtools_for_focused(&mut self) {
        let Some(focused) = self.workspace.active_space().focused_slat else {
            return;
        };
        if let Some(target_id) = self.devtools_target_for(focused) {
            self.close_devtools_for_target(target_id);
            self.focus_slat(target_id);
            self.status_notice = Some("Closed DevTools".to_string());
        } else if self.is_devtools_open_for(focused) {
            self.close_devtools_for_target(focused);
            self.status_notice = Some("Closed DevTools".to_string());
        } else {
            self.open_or_inspect_devtools(focused, None, None);
            self.status_notice = Some("Opened DevTools".to_string());
        }
    }

    pub fn inspect_element_at(&mut self, slat_id: SlatId, x: f32, y: f32) {
        self.open_or_inspect_devtools(slat_id, Some(x), Some(y));
        self.status_notice = Some("Inspecting element in DevTools".to_string());
    }

    fn sync_download_record(&mut self, rec: DownloadRecord) {
        let _ = self.store.upsert_download(&rec);
        if let Some(existing) = self
            .download_history
            .iter_mut()
            .find(|d| d.download_id == rec.download_id)
        {
            *existing = rec;
        } else {
            self.download_history.insert(0, rec);
        }
    }

    pub fn open_downloads_panel(&mut self) {
        self.close_all_overlays();
        self.downloads_open = true;
        self.download_history = self.store.list_downloads(100).unwrap_or_default();
        self.input_mode = InputMode::Downloads;
    }

    pub fn close_downloads_panel(&mut self) {
        self.downloads_open = false;
        if self.input_mode == InputMode::Downloads {
            self.input_mode = InputMode::Normal;
        }
    }

    pub fn toggle_downloads_panel(&mut self) {
        if self.downloads_open {
            self.close_downloads_panel();
        } else {
            self.open_downloads_panel();
        }
    }

    pub fn is_url_bookmarked(&self, url: &str) -> bool {
        self.bookmarked_urls.contains(url.trim())
    }

    pub fn toggle_bookmark_for_focused(&mut self) {
        if let Some(slat_id) = self.workspace.active_space().focused_slat {
            self.toggle_bookmark_for_slat(slat_id);
        }
    }

    pub fn toggle_bookmark_for_slat(&mut self, slat_id: SlatId) {
        let Some((space, slat)) = self.workspace.slat(slat_id) else {
            return;
        };
        let space_id = space.id;
        let url = slat.url.trim().to_string();
        if url.is_empty() || url == "about:blank" {
            self.status_notice = Some("Cannot bookmark blank page".to_string());
            return;
        }
        let title = if slat.title.trim().is_empty() {
            url.clone()
        } else {
            slat.title.clone()
        };
        if self.bookmarked_urls.contains(&url) {
            if let Ok(true) = self.store.remove_bookmark_by_url(&url) {
                self.bookmarked_urls.remove(&url);
                self.refresh_library();
                self.status_notice = Some("Removed bookmark".to_string());
            }
        } else if let Ok(rec) =
            self.store
                .upsert_bookmark(&title, &url, "", Some(space_id), now_epoch_secs())
        {
            self.bookmarked_urls.insert(rec.url);
            self.refresh_library();
            self.status_notice = Some("Saved bookmark".to_string());
        }
    }

    pub fn save_bookmark_for_slat(&mut self, slat_id: SlatId, folder: &str) {
        let Some((space, slat)) = self.workspace.slat(slat_id) else {
            return;
        };
        let space_id = space.id;
        let url = slat.url.trim().to_string();
        if url.is_empty() || url == "about:blank" {
            self.status_notice = Some("Cannot bookmark blank page".to_string());
            return;
        }
        let title = if slat.title.trim().is_empty() {
            url.clone()
        } else {
            slat.title.clone()
        };
        if let Ok(rec) =
            self.store
                .upsert_bookmark(&title, &url, folder, Some(space_id), now_epoch_secs())
        {
            self.bookmarked_urls.insert(rec.url);
            self.refresh_library();
            self.status_notice = Some(if folder.trim().is_empty() {
                "Saved bookmark".to_string()
            } else {
                format!("Saved bookmark to {}", folder.trim())
            });
        }
    }

    pub fn open_library(&mut self, tab: LibraryTab) {
        self.close_all_overlays();
        self.library.open = true;
        self.library.tab = tab;
        self.library.feedback = None;
        self.refresh_library();
        self.input_mode = InputMode::Library;
    }

    pub fn close_library(&mut self) {
        self.library.open = false;
        if self.input_mode == InputMode::Library {
            self.input_mode = InputMode::Normal;
        }
    }

    pub fn refresh_library(&mut self) {
        let q = self.library.query.text.trim();
        self.library_bookmarks = self.store.search_bookmarks(q, 500).unwrap_or_default();
        self.library_history = self
            .store
            .search_history(q, now_epoch_secs(), 500)
            .unwrap_or_default();
        self.bookmarked_urls = self
            .store
            .list_bookmarks(2000)
            .unwrap_or_default()
            .into_iter()
            .map(|b| b.url)
            .collect();
    }

    pub fn delete_bookmark(&mut self, id: i64) {
        if let Ok(true) = self.store.remove_bookmark_by_id(id) {
            self.refresh_library();
            self.library.feedback = Some("Bookmark deleted".to_string());
        }
    }

    pub fn delete_history_entry(&mut self, url: &str) {
        if let Ok(true) = self.store.delete_history_url(url) {
            self.refresh_library();
            self.library.feedback = Some("Removed history entry".to_string());
        }
    }

    pub fn clear_all_history(&mut self) {
        match self.store.clear_history() {
            Ok(count) => {
                self.refresh_library();
                self.library.feedback = Some(format!("Cleared {count} history entries"));
            }
            Err(err) => {
                self.library.feedback = Some(format!("Clear history failed: {err}"));
            }
        }
    }

    pub fn default_bookmarks_html_path(&self) -> Option<PathBuf> {
        if let Some(cfg) = &self.config_path
            && let Some(parent) = cfg.parent()
        {
            return Some(parent.join("bookmarks.html"));
        }
        Config::default_path().and_then(|p| p.parent().map(|d| d.join("bookmarks.html")))
    }

    pub fn export_bookmarks_to_path(&mut self, path: &std::path::Path) -> Result<usize, String> {
        let count = self
            .store
            .list_bookmarks(10_000)
            .map_err(|e| e.to_string())?
            .len();
        let html = self
            .store
            .export_bookmarks_html()
            .map_err(|e| e.to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, html).map_err(|e| e.to_string())?;
        Ok(count)
    }

    pub fn import_bookmarks_from_path(&mut self, path: &std::path::Path) -> Result<usize, String> {
        let html = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let count = self
            .store
            .import_bookmarks_html(&html, now_epoch_secs())
            .map_err(|e| e.to_string())?;
        self.refresh_library();
        Ok(count)
    }

    pub fn export_bookmarks_default(&mut self) {
        let Some(path) = self.default_bookmarks_html_path() else {
            self.library.feedback = Some("No export directory resolved".to_string());
            return;
        };
        match self.export_bookmarks_to_path(&path) {
            Ok(n) => {
                self.library.feedback =
                    Some(format!("Exported {n} bookmarks to {}", path.display()));
            }
            Err(err) => {
                self.library.feedback = Some(format!("Export failed: {err}"));
            }
        }
    }

    pub fn import_bookmarks_default(&mut self) {
        let Some(path) = self.default_bookmarks_html_path() else {
            self.library.feedback = Some("No import directory resolved".to_string());
            return;
        };
        match self.import_bookmarks_from_path(&path) {
            Ok(n) => {
                self.library.feedback =
                    Some(format!("Imported {n} bookmarks from {}", path.display()));
            }
            Err(err) => {
                self.library.feedback = Some(format!("Import failed: {err}"));
            }
        }
    }

    pub fn cancel_download(&mut self, download_id: u64) {
        self.engine.send(HostMsg::CancelDownload { download_id });
        if let Some(toast) = self
            .downloads
            .iter_mut()
            .find(|d| d.download_id == download_id)
        {
            toast.done = true;
            toast.success = false;
            toast.error = Some("Canceled".to_string());
        }
        if let Some(existing) = self
            .download_history
            .iter()
            .find(|d| d.download_id == download_id)
            .cloned()
        {
            let mut updated = existing;
            updated.status = DownloadStatus::Canceled;
            updated.error = Some("Canceled".to_string());
            self.sync_download_record(updated);
        }
    }

    pub fn retry_download(&mut self, download_id: u64) {
        let Some(url) = self
            .download_history
            .iter()
            .find(|d| d.download_id == download_id)
            .map(|d| d.url.clone())
        else {
            return;
        };
        if url.is_empty() {
            return;
        }
        self.navigate_focused(&url);
        self.status_notice = Some("Retrying download...".to_string());
    }

    pub fn remove_download_record(&mut self, download_id: u64) {
        self.downloads.retain(|d| d.download_id != download_id);
        self.download_history
            .retain(|d| d.download_id != download_id);
        let _ = self.store.delete_download(download_id);
    }

    pub fn clear_completed_downloads(&mut self) {
        self.downloads.retain(|d| !d.done);
        self.download_history
            .retain(|d| d.status == DownloadStatus::InProgress);
        let _ = self.store.clear_completed_downloads();
    }

    pub fn open_download_file(&mut self, download_id: u64) {
        let path_opt = self
            .download_history
            .iter()
            .find(|d| d.download_id == download_id)
            .and_then(|d| d.path.clone())
            .or_else(|| {
                self.downloads
                    .iter()
                    .find(|d| d.download_id == download_id)
                    .and_then(|d| d.path.clone())
            });
        let Some(path) = path_opt else {
            self.status_notice = Some("Download path unavailable".to_string());
            return;
        };
        if !path.exists() {
            self.status_notice = Some("Downloaded file not found on disk".to_string());
            return;
        }
        let _ = std::process::Command::new("open").arg(&path).spawn();
    }

    pub fn reveal_download_in_finder(&mut self, download_id: u64) {
        let path_opt = self
            .download_history
            .iter()
            .find(|d| d.download_id == download_id)
            .and_then(|d| d.path.clone())
            .or_else(|| {
                self.downloads
                    .iter()
                    .find(|d| d.download_id == download_id)
                    .and_then(|d| d.path.clone())
            });
        let Some(path) = path_opt else {
            self.status_notice = Some("Download path unavailable".to_string());
            return;
        };
        if !path.exists() {
            self.status_notice = Some("Downloaded file not found on disk".to_string());
            return;
        }
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(&path)
            .spawn();
    }

    pub fn persist_config(&mut self, success_msg: &str) {
        if let Some(ref path) = self.config_path {
            match self.config.save(path) {
                Ok(()) => {
                    self.settings.feedback = Some(success_msg.to_string());
                }
                Err(err) => {
                    self.settings.feedback = Some(format!("Save failed: {err}"));
                }
            }
        } else {
            self.settings.feedback = Some(success_msg.to_string());
        }
    }

    /// Returns `(left_inset, top_inset)` occupied by the active navigation rail.
    pub fn active_rail_insets(&self, win_w: f32) -> (f32, f32) {
        match self.config.rail_position {
            RailPosition::Top => (0.0, SPACE_RAIL_HEIGHT),
            RailPosition::Left => {
                let collapsed = self.config.sidebar_collapsed || win_w < 680.0;
                let w = if collapsed {
                    SIDEBAR_WIDTH_COLLAPSED
                } else {
                    SIDEBAR_WIDTH_EXPANDED
                };
                (w, 0.0)
            }
        }
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.config.theme = mode;
        if let Some(ref handle) = self.app_handle {
            handle.set_color_scheme(color_scheme_of(mode, self.config.theme_preset));
        }
        let msg = format!("Theme: {mode:?}");
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    /// Switches to a curated [`ThemePreset`], applying its signature typography, spacing,
    /// corner radius, accent, and default rail placement (all individually overridable afterward).
    pub fn set_theme_preset(&mut self, preset: ThemePreset, tx: Option<&mut Tx>) {
        self.config.theme_preset = preset;
        self.config.ui_font = preset.default_ui_font();
        self.config.rail_position = preset.default_rail_position();
        self.config.sidebar_collapsed = false;
        self.config.corner_radius = preset.default_corner_radius();
        self.config.window_padding = preset.default_window_padding();
        self.config.slat_gap = preset.default_slat_gap();
        self.config.accent_color = preset.default_accent();

        let (sans, mono) = self.config.ui_font.families();
        if let Some(tx) = tx {
            tx.set_font_families(sans, mono);
            self.pending_font_sync = false;
        } else {
            self.pending_font_sync = true;
        }
        if let Some(ref handle) = self.app_handle {
            handle.set_color_scheme(color_scheme_of(self.config.theme, preset));
        }
        let (vw, vh, scale) = self.last_viewport;
        self.reframe_strip_to_focused();
        self.sync_visibility(vw, vh, scale);
        let msg = format!("Theme preset: {}", preset.label());
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    pub fn set_rail_position(&mut self, position: RailPosition) {
        self.config.rail_position = position;
        self.config.sidebar_collapsed = false;
        let (vw, vh, scale) = self.last_viewport;
        self.reframe_strip_to_focused();
        self.sync_visibility(vw, vh, scale);
        let msg = format!("Navigation rail: {}", position.label());
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    pub fn toggle_sidebar_collapsed(&mut self) {
        if self.config.rail_position == RailPosition::Top {
            self.set_rail_position(RailPosition::Left);
            return;
        }
        self.config.sidebar_collapsed = !self.config.sidebar_collapsed;
        let (vw, vh, scale) = self.last_viewport;
        self.reframe_strip_to_focused();
        self.sync_visibility(vw, vh, scale);
        let msg = if self.config.sidebar_collapsed {
            "Sidebar collapsed".to_string()
        } else {
            "Sidebar expanded".to_string()
        };
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    pub fn set_ui_font(&mut self, font: UiFont, tx: Option<&mut Tx>) {
        self.config.ui_font = font;
        let (sans, mono) = font.families();
        if let Some(tx) = tx {
            tx.set_font_families(sans, mono);
            self.pending_font_sync = false;
        } else {
            self.pending_font_sync = true;
        }
        let msg = format!("Font: {}", font.label());
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    pub fn set_font_size(&mut self, size: UiFontSize) {
        self.config.font_size = size;
        let msg = format!("Font size: {}", size.label());
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    pub fn set_accent_color(&mut self, accent: AccentColor) {
        self.config.accent_color = accent;
        let msg = format!("Accent: {}", accent.label());
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    pub fn set_window_padding(&mut self, padding: WindowPadding) {
        self.config.window_padding = padding;
        let (vw, vh, scale) = self.last_viewport;
        self.reframe_strip_to_focused();
        self.sync_visibility(vw, vh, scale);
        let msg = format!("Window padding: {}", padding.label());
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    pub fn set_slat_gap(&mut self, gap: SlatGap) {
        self.config.slat_gap = gap;
        let (vw, vh, scale) = self.last_viewport;
        self.reframe_strip_to_focused();
        self.sync_visibility(vw, vh, scale);
        let msg = format!("Slat gap: {}", gap.label());
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    pub fn set_corner_radius(&mut self, radius: CornerRadius) {
        self.config.corner_radius = radius;
        let msg = format!("Corner radius: {}", radius.label());
        self.status_notice = Some(msg.clone());
        self.persist_config(&msg);
    }

    pub fn set_search_engine_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            self.settings.feedback = Some("Search URL cannot be empty".to_string());
            return;
        }
        self.config.search_engine_url = trimmed.to_string();
        self.settings.search_engine_input = TextEdit::new(trimmed);
        self.persist_config("Saved search engine URL");
    }

    pub fn save_search_engine_from_settings(&mut self) {
        let next = self.settings.search_engine_input.text.clone();
        self.set_search_engine_url(&next);
    }

    pub fn set_default_new_slat_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            self.settings.feedback = Some("Default Slat URL cannot be empty".to_string());
            return;
        }
        self.config.default_new_slat_url = trimmed.to_string();
        self.settings.new_slat_url_input = TextEdit::new(trimmed);
        self.persist_config("Saved new Slat URL");
    }

    pub fn save_new_slat_url_from_settings(&mut self) {
        let next = self.settings.new_slat_url_input.text.clone();
        self.set_default_new_slat_url(&next);
    }

    pub fn toggle_auto_update_filters(&mut self) {
        self.config.auto_update_filters = !self.config.auto_update_filters;
        let msg = if self.config.auto_update_filters {
            "Auto-update filters: On"
        } else {
            "Auto-update filters: Off"
        };
        self.persist_config(msg);
    }

    pub fn toggle_auto_check_updates(&mut self) {
        self.config.auto_check_updates = !self.config.auto_check_updates;
        self.auto_check_updates_flag
            .store(self.config.auto_check_updates, Ordering::Relaxed);
        let msg = if self.config.auto_check_updates {
            "Auto-check updates: On"
        } else {
            "Auto-check updates: Off"
        };
        self.persist_config(msg);
    }

    pub fn check_for_updates(&mut self, manual: bool) {
        if self.update_state.is_busy() {
            return;
        }
        if manual {
            self.update_state = UpdateState::Checking;
        }
        let updater = Arc::clone(&self.updater);
        let tx = self.update_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        self.rt.spawn(async move {
            let result = tokio::task::spawn_blocking(move || updater.check_latest())
                .await
                .unwrap_or_else(|e| Err(format!("Update check task failed: {e}")));
            let _ = tx.send(UpdateUiEvent::CheckFinished { result, manual });
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, _tx| {
                    app.drain_update_events();
                });
            }
        });
    }

    pub fn install_available_update(&mut self) {
        let Some(release) = self.update_state.available_release().cloned() else {
            return;
        };
        self.update_state = UpdateState::Downloading {
            release: release.clone(),
            progress_pct: None,
        };
        let updater = Arc::clone(&self.updater);
        let tx = self.update_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        self.rt.spawn(async move {
            let progress_tx = tx.clone();
            let progress_waker = waker.clone();
            let progress_handle = app_handle.clone();
            let progress_release = release.clone();
            let stage_release = release.clone();
            let res = tokio::task::spawn_blocking(move || {
                let on_progress = |progress: UpdateProgress| {
                    let _ = progress_tx.send(UpdateUiEvent::Progress {
                        release: progress_release.clone(),
                        progress,
                    });
                    if let Some(ref w) = progress_waker {
                        w();
                    }
                    if let Some(ref handle) = progress_handle {
                        handle.update(|app, _tx| {
                            app.drain_update_events();
                        });
                    }
                };
                updater.download_and_stage(&stage_release, &on_progress)
            })
            .await
            .unwrap_or_else(|e| Err(format!("Update task failed: {e}")));

            match res {
                Ok(staged) => {
                    let _ = tx.send(UpdateUiEvent::Staged { release, staged });
                }
                Err(err) => {
                    let _ = tx.send(UpdateUiEvent::InstallFailed(err));
                }
            }
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, _tx| {
                    app.drain_update_events();
                });
            }
        });
    }

    pub fn open_update_release_notes(&mut self) {
        let Some(rel) = self.update_state.available_release().cloned() else {
            return;
        };
        if !rel.html_url.is_empty() {
            self.close_settings();
            self.open_slat(&rel.html_url);
        }
    }

    pub fn drain_update_events(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.update_msg_rx.try_recv() {
            changed = true;
            match ev {
                UpdateUiEvent::CheckFinished { result, manual } => match result {
                    Ok(Some(rel)) => {
                        if !matches!(
                            self.update_state,
                            UpdateState::Downloading { .. }
                                | UpdateState::Verifying { .. }
                                | UpdateState::Installing { .. }
                        ) {
                            let ver = rel.version.clone();
                            self.update_state = UpdateState::Available(rel);
                            if manual {
                                self.status_notice = Some(format!("Update v{ver} available"));
                            }
                        }
                    }
                    Ok(None) => {
                        if !matches!(
                            self.update_state,
                            UpdateState::Downloading { .. }
                                | UpdateState::Verifying { .. }
                                | UpdateState::Installing { .. }
                        ) {
                            self.update_state = UpdateState::UpToDate {
                                checked_at_epoch: now_epoch_secs(),
                            };
                            if manual {
                                self.status_notice = Some("Slat is up to date".to_string());
                            }
                        }
                    }
                    Err(err) => {
                        if manual {
                            self.update_state = UpdateState::Error(err.clone());
                            self.status_notice = Some(format!("Update check failed: {err}"));
                        }
                    }
                },
                UpdateUiEvent::Progress { release, progress } => match progress {
                    UpdateProgress::Downloading(progress_pct) => {
                        self.update_state = UpdateState::Downloading {
                            release,
                            progress_pct,
                        };
                    }
                    UpdateProgress::Verifying => {
                        self.update_state = UpdateState::Verifying { release };
                    }
                },
                UpdateUiEvent::Staged { release, staged } => {
                    self.update_state = UpdateState::Installing { release };
                    self.dirty = true;
                    self.flush_persistence();
                    self.engine.shutdown();
                    match self.updater.launch_swap_and_relaunch(&staged) {
                        Ok(()) => {
                            if self.updater.should_quit_after_swap() {
                                if let Some(ref handle) = self.app_handle {
                                    handle.quit();
                                } else {
                                    std::process::exit(0);
                                }
                            }
                        }
                        Err(err) => {
                            self.update_state = UpdateState::Error(err.clone());
                            self.status_notice = Some(format!("Update failed: {err}"));
                        }
                    }
                }
                UpdateUiEvent::InstallFailed(err) => {
                    self.update_state = UpdateState::Error(err.clone());
                    self.status_notice = Some(format!("Update failed: {err}"));
                }
            }
        }
        changed
    }

    pub fn reload_filters_from_settings(&mut self) {
        self.engine.send(HostMsg::ReloadFilters);
        let msg = "Reloaded local filter lists";
        self.status_notice = Some(msg.to_string());
        self.settings.feedback = Some(msg.to_string());
    }

    pub fn save_widevine_path_from_settings(&mut self) {
        let trimmed = self.settings.widevine_path_input.text.trim().to_string();
        if trimmed.is_empty() {
            self.clear_widevine_path_from_settings();
            return;
        }
        self.config.widevine_cdm_path = Some(PathBuf::from(&trimmed));
        self.settings.widevine_path_input = TextEdit::new(&trimmed);
        self.persist_config("Saved Widevine CDM path (restart Slat Engine)");
    }

    pub fn clear_widevine_path_from_settings(&mut self) {
        self.config.widevine_cdm_path = None;
        self.settings.widevine_path_input = TextEdit::new("");
        self.persist_config("Cleared Widevine CDM path");
    }

    pub fn reset_settings_to_defaults(&mut self, tx: Option<&mut Tx>) {
        let defaults = Config::default();
        self.config.theme = defaults.theme;
        self.config.ui_font = defaults.ui_font;
        self.config.font_size = defaults.font_size;
        self.config.accent_color = defaults.accent_color;
        self.config.window_padding = defaults.window_padding;
        self.config.slat_gap = defaults.slat_gap;
        self.config.corner_radius = defaults.corner_radius;
        self.config.search_engine_url = defaults.search_engine_url;
        self.config.default_new_slat_url = defaults.default_new_slat_url;
        self.config.auto_update_filters = defaults.auto_update_filters;
        self.config.auto_check_updates = defaults.auto_check_updates;
        self.auto_check_updates_flag
            .store(self.config.auto_check_updates, Ordering::Relaxed);
        self.config.widevine_cdm_path = defaults.widevine_cdm_path;
        self.config.keybindings = defaults.keybindings;
        self.settings.recording_action = None;
        self.key_router
            .set_overrides(self.config.keybindings.clone());
        if let Some(ref handle) = self.app_handle {
            handle.set_color_scheme(color_scheme_of(self.config.theme, self.config.theme_preset));
        }
        let (sans, mono) = self.config.ui_font.families();
        if let Some(tx) = tx {
            tx.set_font_families(sans, mono);
            self.pending_font_sync = false;
        } else {
            self.pending_font_sync = true;
        }
        let (vw, vh, scale) = self.last_viewport;
        self.reframe_strip_to_focused();
        self.sync_visibility(vw, vh, scale);
        self.sync_settings_inputs();
        self.persist_config("Reset settings to defaults");
    }

    fn load_deadbolt_logins(&mut self, origin: String) {
        self.deadbolt_picker.loading = true;
        self.deadbolt_picker.error = None;
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        self.rt.spawn(async move {
            let result = backend.list_logins(&origin).await;
            let _ = tx.send(DeadboltUiEvent::LoginsLoaded { origin, result });
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
    }

    pub fn trigger_deadbolt_unlock(&mut self) {
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        self.rt.spawn(async move {
            let result = backend.unlock().await;
            let status = backend.status();
            let _ = tx.send(DeadboltUiEvent::StatusChanged(status));
            let _ = tx.send(DeadboltUiEvent::Unlocked(result));
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
    }

    pub fn trigger_deadbolt_fill(&mut self, login_ref: &str, copy_otp_only: bool) {
        let Some(slat_id) = self.deadbolt_picker.slat_id else {
            return;
        };
        let frame_id = self.deadbolt_picker.frame_id.clone();
        let origin = self.deadbolt_picker.origin.clone();
        if origin.is_empty() {
            return;
        }
        let login_ref = login_ref.to_string();
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        self.rt.spawn(async move {
            let result = backend.fill_login(&origin, &login_ref).await;
            let _ = tx.send(DeadboltUiEvent::FillReady {
                slat_id,
                frame_id,
                copy_otp_only,
                result,
            });
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
    }

    pub fn trigger_deadbolt_generate(&mut self) {
        let Some(slat_id) = self.deadbolt_picker.slat_id else {
            return;
        };
        let frame_id = self.deadbolt_picker.frame_id.clone();
        let origin = self.deadbolt_picker.origin.clone();
        if origin.is_empty() {
            return;
        }
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        self.rt.spawn(async move {
            let result = backend
                .generate_password(&origin, GenerateRules::default())
                .await;
            let _ = tx.send(DeadboltUiEvent::PasswordGenerated {
                slat_id,
                frame_id,
                result,
            });
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
    }

    pub(crate) fn check_submitted_login(
        &mut self,
        slat_id: SlatId,
        origin: String,
        url: String,
        title: String,
        username: String,
        password: String,
    ) {
        if password.is_empty() {
            return;
        }
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        self.rt.spawn(async move {
            let user_opt = (!username.is_empty()).then_some(username.as_str());
            let banner = match backend.check_submitted(&origin, user_opt, &password).await {
                Ok(SubmitCheckResult::New) => Some(SaveLoginBanner {
                    slat_id,
                    origin,
                    url,
                    title,
                    username,
                    password,
                    existing_login_ref: None,
                }),
                Ok(SubmitCheckResult::Changed { login_ref }) => Some(SaveLoginBanner {
                    slat_id,
                    origin,
                    url,
                    title,
                    username,
                    password,
                    existing_login_ref: Some(login_ref),
                }),
                _ => None,
            };
            let _ = tx.send(DeadboltUiEvent::SubmitChecked { banner });
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
    }

    pub fn confirm_save_login_banner(&mut self) {
        let Some(banner) = self.save_banner.take() else {
            return;
        };
        let backend = Arc::clone(&self.deadbolt);
        let tx = self.deadbolt_msg_tx.clone();
        let waker = self.waker.clone();
        let app_handle = self.app_handle.clone();
        self.rt.spawn(async move {
            let result = backend
                .save_login(
                    &banner.origin,
                    banner.existing_login_ref.as_deref(),
                    &banner.title,
                    &banner.url,
                    &banner.username,
                    &banner.password,
                )
                .await;
            let _ = tx.send(DeadboltUiEvent::Saved(result));
            if let Some(ref w) = waker {
                w();
            }
            if let Some(ref handle) = app_handle {
                handle.update(|app, tx| {
                    app.drain_deadbolt_events(Some(tx));
                });
            }
        });
    }

    pub fn drain_deadbolt_events(&mut self, mut tx_opt: Option<&mut Tx>) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.deadbolt_msg_rx.try_recv() {
            changed = true;
            match ev {
                DeadboltUiEvent::StatusChanged(status) => {
                    let was_ready = self.vault_status == VaultStatus::Ready;
                    self.vault_status = status;
                    if !was_ready && status == VaultStatus::Ready {
                        if self.deadbolt_picker.open && !self.deadbolt_picker.origin.is_empty() {
                            self.load_deadbolt_logins(self.deadbolt_picker.origin.clone());
                        }
                        if self.passkey_prompt.open && !self.passkey_prompt.origin.is_empty() {
                            self.passkey_prompt.loading = true;
                            self.load_passkeys_for_prompt(
                                self.passkey_prompt.slat_id.unwrap_or(SlatId(0)),
                                self.passkey_prompt.request_id,
                                self.passkey_prompt.origin.clone(),
                                self.passkey_prompt.rp_id.clone(),
                                false,
                            );
                        }
                        let to_load: Vec<(SlatId, u64, String, Option<String>)> = self
                            .conditional_passkeys
                            .values()
                            .filter(|c| !c.loaded)
                            .map(|c| (c.slat_id, c.request_id, c.origin.clone(), c.rp_id.clone()))
                            .collect();
                        for (sid, req_id, origin, rp_id) in to_load {
                            self.load_passkeys_for_prompt(sid, req_id, origin, rp_id, true);
                        }
                    }
                }
                DeadboltUiEvent::Unlocked(res) => match res {
                    Ok(UnlockOutcome::Unlocked) => {
                        self.vault_status = VaultStatus::Ready;
                        if self.deadbolt_picker.open && !self.deadbolt_picker.origin.is_empty() {
                            self.load_deadbolt_logins(self.deadbolt_picker.origin.clone());
                        }
                        if self.passkey_prompt.open && !self.passkey_prompt.origin.is_empty() {
                            self.passkey_prompt.loading = true;
                            self.passkey_prompt.error = None;
                            self.load_passkeys_for_prompt(
                                self.passkey_prompt.slat_id.unwrap_or(SlatId(0)),
                                self.passkey_prompt.request_id,
                                self.passkey_prompt.origin.clone(),
                                self.passkey_prompt.rp_id.clone(),
                                false,
                            );
                        }
                        let to_load: Vec<(SlatId, u64, String, Option<String>)> = self
                            .conditional_passkeys
                            .values()
                            .filter(|c| !c.loaded)
                            .map(|c| (c.slat_id, c.request_id, c.origin.clone(), c.rp_id.clone()))
                            .collect();
                        for (sid, req_id, origin, rp_id) in to_load {
                            self.load_passkeys_for_prompt(sid, req_id, origin, rp_id, true);
                        }
                    }
                    Ok(UnlockOutcome::AppActivated { .. }) => {
                        self.status_notice = Some("Unlock in Deadbolt window".to_string());
                    }
                    Err(err) => {
                        if self.passkey_prompt.open {
                            self.passkey_prompt.error = Some(err.to_string());
                        } else {
                            self.deadbolt_picker.error = Some(err.to_string());
                        }
                    }
                },
                DeadboltUiEvent::LoginsLoaded { origin, result } => {
                    if self.deadbolt_picker.origin == origin {
                        self.deadbolt_picker.loading = false;
                        match result {
                            Ok(logins) => {
                                self.deadbolt_picker.logins = logins;
                                self.deadbolt_picker.selected = 0;
                            }
                            Err(err) => {
                                self.deadbolt_picker.error = Some(err.to_string());
                            }
                        }
                    }
                }
                DeadboltUiEvent::FillReady {
                    slat_id,
                    frame_id,
                    copy_otp_only,
                    result,
                } => match result {
                    Ok(values) => {
                        if copy_otp_only {
                            if let Some(ref otp) = values.otp {
                                self.last_clipboard_copy = Some(otp.clone());
                                if let Some(ref mut tx) = tx_opt {
                                    tx.copy(otp);
                                }
                                self.status_notice = Some("Copied TOTP".to_string());
                            } else {
                                self.deadbolt_picker.error =
                                    Some("No TOTP configured for login".to_string());
                            }
                        } else {
                            self.engine.send(HostMsg::FillCredentials {
                                slat_id,
                                frame_id,
                                username: values.username.clone().unwrap_or_default(),
                                password: values.password.clone().unwrap_or_default(),
                                otp: values.otp.clone(),
                            });
                            self.close_deadbolt_picker();
                        }
                    }
                    Err(err) => {
                        self.deadbolt_picker.error = Some(err.to_string());
                    }
                },
                DeadboltUiEvent::PasswordGenerated {
                    slat_id,
                    frame_id,
                    result,
                } => match result {
                    Ok(gen_pw) => {
                        self.deadbolt_picker.generated_preview =
                            Some((gen_pw.id.clone(), "<generated>".to_string()));
                        self.engine.send(HostMsg::FillCredentials {
                            slat_id,
                            frame_id,
                            username: String::new(),
                            password: gen_pw.password.clone(),
                            otp: None,
                        });
                        self.status_notice = Some("Generated & filled password".to_string());
                    }
                    Err(err) => {
                        self.deadbolt_picker.error = Some(err.to_string());
                    }
                },
                DeadboltUiEvent::SubmitChecked { banner } => {
                    if banner.is_some() {
                        self.save_banner = banner;
                    }
                }
                DeadboltUiEvent::Saved(res) => match res {
                    Ok(saved) => {
                        self.status_notice = Some(if saved.created {
                            "Saved login in Deadbolt".to_string()
                        } else {
                            "Updated login in Deadbolt".to_string()
                        });
                    }
                    Err(err) => {
                        self.status_notice = Some(format!("Deadbolt save failed: {err}"));
                    }
                },
                DeadboltUiEvent::PasskeysListed {
                    request_id,
                    conditional,
                    slat_id,
                    result,
                } => {
                    if conditional {
                        if let Some(cond) = self.conditional_passkeys.get_mut(&slat_id)
                            && cond.request_id == request_id
                        {
                            cond.loaded = true;
                            if let Ok(listed) = result {
                                cond.effective_rp_id = listed.rp_id;
                                cond.passkeys = Self::filter_passkeys_by_allow(
                                    listed.passkeys,
                                    cond.allow.as_deref(),
                                );
                            }
                        }
                    } else if self.passkey_prompt.open
                        && self.passkey_prompt.request_id == request_id
                    {
                        self.passkey_prompt.loading = false;
                        match result {
                            Ok(listed) => {
                                self.passkey_prompt.can_verify = listed.can_verify;
                                self.passkey_prompt.effective_rp_id = listed.rp_id;
                                if let PasskeyPromptKind::Get { allow, passkeys } =
                                    &mut self.passkey_prompt.kind
                                {
                                    *passkeys = Self::filter_passkeys_by_allow(
                                        listed.passkeys,
                                        allow.as_deref(),
                                    );
                                    self.passkey_prompt.selected = 0;
                                }
                            }
                            Err(err) => {
                                self.passkey_prompt.error = Some(err.to_string());
                            }
                        }
                    }
                }
                DeadboltUiEvent::PasskeyCreated {
                    slat_id,
                    request_id,
                    result,
                } => {
                    if self
                        .active_passkey_task
                        .as_ref()
                        .is_some_and(|(id, _)| *id == request_id)
                    {
                        self.active_passkey_task = None;
                    }
                    if !self.passkey_prompt.open || self.passkey_prompt.request_id != request_id {
                        continue;
                    }
                    self.passkey_prompt.busy = false;
                    match result {
                        Ok(created) => {
                            self.passkey_prompt.open = false;
                            if self.input_mode == InputMode::PasskeyPrompt {
                                self.input_mode = InputMode::Normal;
                            }
                            self.status_notice = Some("Saved passkey in Deadbolt".to_string());
                            self.engine.send(HostMsg::PasskeyReply {
                                slat_id,
                                request_id,
                                reply: PasskeyReplyPayload::Created(PasskeyCreatedPayload {
                                    credential_id: created.credential_id,
                                    client_data_json: created.client_data_json,
                                    attestation_object: created.attestation_object,
                                    authenticator_data: created.authenticator_data,
                                    public_key: created.public_key,
                                }),
                            });
                        }
                        Err(DeadboltError::AlreadyExists) => {
                            self.passkey_prompt.open = false;
                            if self.input_mode == InputMode::PasskeyPrompt {
                                self.input_mode = InputMode::Normal;
                            }
                            self.status_notice = Some(
                                "A passkey for this account already exists in Deadbolt".to_string(),
                            );
                            self.engine.send(HostMsg::PasskeyReply {
                                slat_id,
                                request_id,
                                reply: PasskeyReplyPayload::Error {
                                    name: "InvalidStateError".to_string(),
                                    message: "A passkey for this account already exists."
                                        .to_string(),
                                },
                            });
                        }
                        Err(DeadboltError::Cancelled) => {
                            self.passkey_prompt.error = Some(
                                "Touch ID cancelled — press Enter to retry or Esc to cancel."
                                    .to_string(),
                            );
                        }
                        Err(err) => {
                            self.passkey_prompt.error = Some(err.to_string());
                        }
                    }
                }
                DeadboltUiEvent::PasskeyAssertion {
                    slat_id,
                    request_id,
                    conditional,
                    result,
                } => {
                    if self
                        .active_passkey_task
                        .as_ref()
                        .is_some_and(|(id, _)| *id == request_id)
                    {
                        self.active_passkey_task = None;
                    }
                    if conditional {
                        match result {
                            Ok(assertion) => {
                                self.conditional_passkeys.remove(&slat_id);
                                self.close_deadbolt_picker();
                                self.status_notice = Some("Signed in with passkey".to_string());
                                self.engine.send(HostMsg::PasskeyReply {
                                    slat_id,
                                    request_id,
                                    reply: PasskeyReplyPayload::Assertion(
                                        PasskeyAssertionPayload {
                                            credential_id: assertion.credential_id,
                                            client_data_json: assertion.client_data_json,
                                            authenticator_data: assertion.authenticator_data,
                                            signature: assertion.signature,
                                            user_handle: assertion.user_handle,
                                        },
                                    ),
                                });
                            }
                            Err(err) => {
                                self.deadbolt_picker.error = Some(err.to_string());
                            }
                        }
                    } else if self.passkey_prompt.open
                        && self.passkey_prompt.request_id == request_id
                    {
                        self.passkey_prompt.busy = false;
                        match result {
                            Ok(assertion) => {
                                self.passkey_prompt.open = false;
                                if self.input_mode == InputMode::PasskeyPrompt {
                                    self.input_mode = InputMode::Normal;
                                }
                                self.status_notice = Some("Signed in with passkey".to_string());
                                self.engine.send(HostMsg::PasskeyReply {
                                    slat_id,
                                    request_id,
                                    reply: PasskeyReplyPayload::Assertion(
                                        PasskeyAssertionPayload {
                                            credential_id: assertion.credential_id,
                                            client_data_json: assertion.client_data_json,
                                            authenticator_data: assertion.authenticator_data,
                                            signature: assertion.signature,
                                            user_handle: assertion.user_handle,
                                        },
                                    ),
                                });
                            }
                            Err(DeadboltError::Cancelled) => {
                                self.passkey_prompt.error = Some(
                                    "Touch ID cancelled — press Enter to retry or Esc to cancel."
                                        .to_string(),
                                );
                            }
                            Err(err) => {
                                self.passkey_prompt.error = Some(err.to_string());
                            }
                        }
                    }
                }
            }
        }
        changed
    }

    fn handle_hint_key(&mut self, ev: &KeyEvent) -> bool {
        if ev.key == Key::Escape {
            self.hint_session = None;
            self.input_mode = InputMode::Normal;
            return true;
        }
        let Some(slat_id) = self.workspace.active_space().focused_slat else {
            return false;
        };
        let Some(ref mut session) = self.hint_session else {
            return false;
        };
        match &ev.key {
            Key::Backspace => session.backspace(),
            Key::Text(txt) => {
                let mut matched_target = None;
                let new_slat = session.new_slat;
                for ch in txt.chars() {
                    if let HintStep::Matched(target) = session.push_char(ch) {
                        matched_target = Some(target);
                        break;
                    }
                }
                if let Some(target) = matched_target {
                    self.hint_session = None;
                    self.input_mode = InputMode::Normal;
                    self.engine.send(HostMsg::ActivateHint {
                        slat_id,
                        target_id: target.id,
                        new_slat,
                    });
                }
                true
            }
            _ => false,
        }
    }

    fn handle_overview_key(&mut self, ev: &KeyEvent) -> bool {
        let total = self.workspace.active_space().slats.len();
        match &ev.key {
            Key::Escape => {
                self.close_overview();
                true
            }
            Key::Backspace => {
                if let Some(ref mut session) = self.overview.session {
                    session.backspace();
                }
                true
            }
            Key::Enter => {
                let target = self
                    .workspace
                    .active_space()
                    .slats
                    .get(self.overview.selected_index)
                    .map(|s| s.id);
                if let Some(slat_id) = target {
                    self.jump_to_slat_from_overview(slat_id);
                }
                true
            }
            Key::Left => {
                if total > 0 && self.overview.selected_index > 0 {
                    self.overview.selected_index -= 1;
                }
                true
            }
            Key::Right => {
                if total > 0 && self.overview.selected_index + 1 < total {
                    self.overview.selected_index += 1;
                }
                true
            }
            Key::Up | Key::Down => {
                if total > 0 {
                    let (vw, vh, _) = self.last_viewport;
                    let (grid_vw, grid_vh) = views::overview::overview_grid_bounds(vw, vh);
                    let cols = compute_overview_layout(
                        self.workspace.active_space(),
                        grid_vw,
                        grid_vh,
                        views::overview::OVERVIEW_GAP,
                    )
                    .cols
                    .max(1);
                    if ev.key == Key::Up {
                        if self.overview.selected_index >= cols {
                            self.overview.selected_index -= cols;
                        }
                    } else {
                        let next = self.overview.selected_index + cols;
                        if next < total {
                            self.overview.selected_index = next;
                        } else {
                            self.overview.selected_index = total - 1;
                        }
                    }
                }
                true
            }
            Key::Text(txt) => {
                // Keep bare letters strictly for hint matching inside Overview.
                let mut matched = None;
                if let Some(ref mut session) = self.overview.session {
                    for ch in txt.chars() {
                        if let OverviewHintStep::Matched(slat_id) = session.push_char(ch) {
                            matched = Some(slat_id);
                            break;
                        }
                    }
                }
                if let Some(slat_id) = matched {
                    self.jump_to_slat_from_overview(slat_id);
                }
                true
            }
            _ => true,
        }
    }

    fn handle_deadbolt_picker_key(&mut self, ev: &KeyEvent) -> bool {
        let passkey_count = self
            .deadbolt_picker
            .slat_id
            .and_then(|sid| self.conditional_passkeys.get(&sid))
            .map_or(0, |c| c.passkeys.len());
        let login_count = self.deadbolt_picker.logins.len();
        let count = passkey_count + login_count;
        match &ev.key {
            Key::Escape => {
                self.close_deadbolt_picker();
                true
            }
            Key::Down => {
                if count > 0 {
                    self.deadbolt_picker.selected = (self.deadbolt_picker.selected + 1) % count;
                }
                true
            }
            Key::Up => {
                if count > 0 {
                    self.deadbolt_picker.selected = if self.deadbolt_picker.selected == 0 {
                        count - 1
                    } else {
                        self.deadbolt_picker.selected - 1
                    };
                }
                true
            }
            Key::Enter => {
                match self.vault_status {
                    VaultStatus::Locked { .. } => self.trigger_deadbolt_unlock(),
                    VaultStatus::Ready => {
                        if self.deadbolt_picker.selected < passkey_count {
                            if let Some(pk_ref) = self
                                .deadbolt_picker
                                .slat_id
                                .and_then(|sid| self.conditional_passkeys.get(&sid))
                                .and_then(|c| c.passkeys.get(self.deadbolt_picker.selected))
                                .map(|pk| pk.passkey_ref.clone())
                            {
                                self.trigger_conditional_passkey_fill(&pk_ref);
                            }
                        } else if let Some(login) = self
                            .deadbolt_picker
                            .logins
                            .get(self.deadbolt_picker.selected.saturating_sub(passkey_count))
                        {
                            let lref = login.login_ref.clone();
                            self.trigger_deadbolt_fill(&lref, false);
                        }
                    }
                    _ => {}
                }
                true
            }
            Key::Text(s) => match s.as_str() {
                "j" => {
                    if count > 0 {
                        self.deadbolt_picker.selected = (self.deadbolt_picker.selected + 1) % count;
                    }
                    true
                }
                "k" => {
                    if count > 0 {
                        self.deadbolt_picker.selected = if self.deadbolt_picker.selected == 0 {
                            count - 1
                        } else {
                            self.deadbolt_picker.selected - 1
                        };
                    }
                    true
                }
                "c" => {
                    if self.deadbolt_picker.selected >= passkey_count
                        && let Some(login) = self
                            .deadbolt_picker
                            .logins
                            .get(self.deadbolt_picker.selected.saturating_sub(passkey_count))
                    {
                        let lref = login.login_ref.clone();
                        self.trigger_deadbolt_fill(&lref, true);
                    }
                    true
                }
                "g" => {
                    self.trigger_deadbolt_generate();
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn handle_passkey_prompt_key(&mut self, ev: &KeyEvent) -> bool {
        let count = match &self.passkey_prompt.kind {
            PasskeyPromptKind::Get { passkeys, .. } => passkeys.len(),
            PasskeyPromptKind::Create { .. } => 0,
        };
        match &ev.key {
            Key::Escape => {
                self.cancel_passkey_prompt();
                true
            }
            Key::Down => {
                if count > 0 {
                    self.passkey_prompt.selected = (self.passkey_prompt.selected + 1) % count;
                }
                true
            }
            Key::Up => {
                if count > 0 {
                    self.passkey_prompt.selected = if self.passkey_prompt.selected == 0 {
                        count - 1
                    } else {
                        self.passkey_prompt.selected - 1
                    };
                }
                true
            }
            Key::Enter => {
                self.confirm_passkey_prompt();
                true
            }
            Key::Text(s) => match s.as_str() {
                "j" => {
                    if count > 0 {
                        self.passkey_prompt.selected = (self.passkey_prompt.selected + 1) % count;
                    }
                    true
                }
                "k" => {
                    if count > 0 {
                        self.passkey_prompt.selected = if self.passkey_prompt.selected == 0 {
                            count - 1
                        } else {
                            self.passkey_prompt.selected - 1
                        };
                    }
                    true
                }
                _ => true,
            },
            _ => true,
        }
    }

    fn handle_help_key(&mut self, ev: &KeyEvent) -> bool {
        match &ev.key {
            Key::Escape => {
                self.close_help();
                true
            }
            Key::Text(s) if s == "?" || s == "q" => {
                self.close_help();
                true
            }
            _ => true,
        }
    }

    fn handle_context_menu_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let count = actionable_count(&self.context_menu.entries);
        match &ev.key {
            Key::Escape => {
                self.close_context_menu();
                true
            }
            Key::Down => {
                if count > 0 {
                    self.context_menu.selected = (self.context_menu.selected + 1) % count;
                }
                true
            }
            Key::Up => {
                if count > 0 {
                    self.context_menu.selected = if self.context_menu.selected == 0 {
                        count - 1
                    } else {
                        self.context_menu.selected - 1
                    };
                }
                true
            }
            Key::Enter => {
                if let Some(item) =
                    nth_actionable(&self.context_menu.entries, self.context_menu.selected).cloned()
                {
                    self.execute_context_menu_action(item.action, Some(tx));
                } else {
                    self.close_context_menu();
                }
                true
            }
            Key::Text(s) => match s.as_str() {
                "j" => {
                    if count > 0 {
                        self.context_menu.selected = (self.context_menu.selected + 1) % count;
                    }
                    true
                }
                "k" => {
                    if count > 0 {
                        self.context_menu.selected = if self.context_menu.selected == 0 {
                            count - 1
                        } else {
                            self.context_menu.selected - 1
                        };
                    }
                    true
                }
                _ => true,
            },
            _ => true,
        }
    }

    pub fn handle_global_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.settings.open && self.settings.recording_action.is_some() {
            return self.record_keybinding_event(ev);
        }
        let stroke = rune_key_to_stroke(ev);
        let page_focused = self
            .workspace
            .active_space()
            .focused()
            .is_some_and(|s| s.input_focused);

        // Cmd chords always preempt modal overlays (Hint, DeadboltPicker, PasskeyPrompt, Help, etc.).
        if !stroke.modifiers.cmd {
            match self.input_mode {
                InputMode::Hint => return self.handle_hint_key(ev),
                InputMode::Overview => return self.handle_overview_key(ev),
                InputMode::DeadboltPicker => return self.handle_deadbolt_picker_key(ev),
                InputMode::PasskeyPrompt => return self.handle_passkey_prompt_key(ev),
                InputMode::Help => return self.handle_help_key(ev),
                InputMode::ContextMenu => return self.handle_context_menu_key(ev, tx),
                _ => {}
            }
        }

        match self
            .key_router
            .route(self.input_mode, page_focused, &stroke)
        {
            RouteOutcome::Action(action) => {
                if matches!(action, Action::Quit) {
                    self.flush_persistence();
                    self.engine.shutdown();
                    return false;
                }
                if let Action::CopyUrl = action
                    && let Some(slat) = self.workspace.active_space().focused()
                {
                    tx.copy(&slat.url);
                }
                self.dispatch_action(action)
            }
            RouteOutcome::PendingChord => true,
            RouteOutcome::ForwardToPage => {
                if matches!(
                    self.input_mode,
                    InputMode::Settings
                        | InputMode::SpaceManager
                        | InputMode::Downloads
                        | InputMode::Library
                ) {
                    return false;
                }
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(key_event_to_host_msg(slat_id, ev));
                }
                false
            }
            RouteOutcome::Ignore => false,
        }
    }
}

pub fn rune_key_to_stroke(ev: &KeyEvent) -> KeyStroke {
    let key = match &ev.key {
        Key::Text(s) => s.clone(),
        Key::Command(c) => c.to_string(),
        Key::Escape => "Escape".to_string(),
        Key::Enter => "Enter".to_string(),
        Key::Backspace => "Backspace".to_string(),
        Key::Tab => "Tab".to_string(),
        Key::Left => "ArrowLeft".to_string(),
        Key::Right => "ArrowRight".to_string(),
        Key::Up => "ArrowUp".to_string(),
        Key::Down => "ArrowDown".to_string(),
        other => format!("{other:?}"),
    };
    let modifiers: Modifiers = rune_mods_to_ipc(ev.mods);
    KeyStroke { key, modifiers }
}

fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn setup(app: &mut SlatApp, waker: Waker) {
    app.waker = Some(waker.clone());
    app.engine.set_waker(waker.clone());
    if let Some(mut rx) = app.vault_rx.take() {
        let tx = app.deadbolt_msg_tx.clone();
        let w = waker.clone();
        let app_handle = app.app_handle.clone();
        app.rt.spawn(async move {
            while rx.changed().await.is_ok() {
                let status = *rx.borrow();
                if tx.send(DeadboltUiEvent::StatusChanged(status)).is_err() {
                    break;
                }
                w();
                if let Some(ref handle) = app_handle {
                    handle.update(|app, tx| {
                        app.drain_deadbolt_events(Some(tx));
                    });
                }
            }
        });
    }
    if app.updater.supports_background_checks() {
        let updater = Arc::clone(&app.updater);
        let auto_flag = Arc::clone(&app.auto_check_updates_flag);
        let tx = app.update_msg_tx.clone();
        let w = waker;
        let app_handle = app.app_handle.clone();
        app.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(8)).await;
            let mut interval = tokio::time::interval(Duration::from_secs(4 * 60 * 60));
            loop {
                interval.tick().await;
                if !auto_flag.load(Ordering::Relaxed) {
                    continue;
                }
                let u = Arc::clone(&updater);
                let result = tokio::task::spawn_blocking(move || u.check_latest())
                    .await
                    .unwrap_or_else(|e| Err(format!("Update check task failed: {e}")));
                let should_wake = matches!(result, Ok(Some(_)));
                if tx
                    .send(UpdateUiEvent::CheckFinished {
                        result,
                        manual: false,
                    })
                    .is_err()
                {
                    break;
                }
                if should_wake {
                    w();
                    if let Some(ref handle) = app_handle {
                        handle.update(|app, _tx| {
                            app.drain_update_events();
                        });
                    }
                }
            }
        });
    }
}

fn poll(app: &mut SlatApp, _now_s: f64, tx: &mut Tx) -> bool {
    let mut changed = app.drain_engine_events();
    if app.pending_font_sync {
        app.pending_font_sync = false;
        let (sans, mono) = app.config.ui_font.families();
        tx.set_font_families(sans, mono);
        changed = true;
    }
    if app.drain_deadbolt_events(Some(tx)) {
        changed = true;
    }
    if app.drain_update_events() {
        changed = true;
    }
    if app.step_strip_scroll_animation() {
        changed = true;
    }
    if app.dirty
        && app
            .dirty_since
            .is_some_and(|ts| ts.elapsed() >= Duration::from_millis(300))
    {
        app.flush_persistence();
    }
    changed
}

fn on_key(app: &mut SlatApp, ev: &KeyEvent, tx: &mut Tx) -> bool {
    app.handle_global_key(ev, tx)
}

fn view(state: &SlatApp, cx: &mut Cx<SlatApp>) -> El {
    cx.keyboard_focus_only();
    cx.no_focus_rescue();
    let palette = ThemePalette::for_appearance(
        state.config.theme_preset,
        state.config.theme,
        state.config.accent_color,
        state.config.font_size,
        state.config.corner_radius,
        cx.system_dark(),
    );
    cx.foreground(palette.fg);
    cx.press_cursor(rune::Cursor::Pointer);

    let (win_w, win_h) = cx.window_size();
    let (rail_left_w, rail_top_h) = state.active_rail_insets(win_w);
    let workspace_w = (win_w - rail_left_w).max(1.0);
    let workspace_h = (win_h - rail_top_h).max(1.0);

    let collapsed = state.config.rail_position == RailPosition::Left
        && (state.config.sidebar_collapsed || win_w < 680.0);
    let need_layout_rects =
        !state.overview.open || (state.config.rail_position == RailPosition::Left && !collapsed);
    let (layout_rects, pagination_pill) = if need_layout_rects {
        state.active_layout_rects(workspace_w, workspace_h)
    } else {
        (Vec::new(), None)
    };

    let main_area = if state.overview.open {
        views::overview::view(state, &palette, workspace_w, workspace_h)
    } else {
        views::workspace::view(
            state,
            &palette,
            &layout_rects,
            pagination_pill.as_deref(),
            workspace_w,
            workspace_h,
        )
    };

    let active_space_idx = state
        .workspace
        .spaces
        .iter()
        .position(|s| s.id == state.workspace.active_space)
        .unwrap_or(0);

    let mut shell = match state.config.rail_position {
        RailPosition::Top => col()
            .key("slat-shell")
            .w_full()
            .h_full()
            .fill(palette.bg)
            .child(views::space_rail::view(
                state,
                &palette,
                cx.titlebar_inset(),
                win_w,
            ))
            .child(main_area),
        RailPosition::Left => row()
            .key("slat-shell")
            .w_full()
            .h_full()
            .fill(palette.bg)
            .child(views::space_sidebar::view(
                state,
                &palette,
                cx.titlebar_inset(),
                collapsed,
                &layout_rects,
            ))
            .child(
                col()
                    .key("slat-main-slot")
                    .grow(1.0)
                    .min_w(0.0)
                    .h_full()
                    .child(main_area),
            ),
    };

    if let Some((top, bottom)) = palette.shell_gradient_for_space(active_space_idx) {
        shell = shell.linear_gradient(
            std::f32::consts::FRAC_PI_4 * 3.0,
            [(0.0, top), (1.0, bottom)],
        );
    } else if let Some(material) = palette.shell_material {
        shell = shell.system_material(material);
    }

    let layout = shell;

    let mut root = el()
        .key("slat-root")
        .w_full()
        .h_full()
        .clip_soft(0.0)
        .child(layout);

    if state.omnibar.open {
        root = root.child(views::omnibar::view(state, &palette));
    }
    if state.deadbolt_picker.open {
        root = root.child(views::deadbolt_ui::render_picker(state, &palette));
    }
    if state.passkey_prompt.open {
        root = root.child(views::passkey_ui::render_prompt(
            state, &palette, win_w, win_h,
        ));
    }
    if state.find_bar.open {
        root = root.child(views::find_bar::view(state, &palette));
    }
    if !state.downloads.is_empty() {
        root = root.child(views::downloads_toast::view(state, &palette));
    }
    if state.help_open {
        root = root.child(views::help_overlay::view(
            &state.config.keybindings,
            &palette,
            win_w,
            win_h,
        ));
    }
    if state.settings.open {
        root = root.child(views::settings_panel::view(state, &palette, win_w, win_h));
    }
    if state.space_manager.open {
        root = root.child(views::space_manager::view(state, &palette, win_w, win_h));
    }
    if state.context_menu.open {
        root = root.child(views::context_menu::view(state, &palette, win_w, win_h));
    }
    if state.downloads_open {
        root = root.child(views::downloads_panel::view(state, &palette, win_w, win_h));
    }
    if state.library.open {
        root = root.child(views::library_panel::view(state, &palette, win_w, win_h));
    }

    root
}

const UI_FONT_FAMILY: &str = "OpenMono";

static UI_FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/OpenMono-Regular.ttf"),
    include_bytes!("../assets/fonts/OpenMono-Medium.ttf"),
    include_bytes!("../assets/fonts/OpenMono-SemiBold.ttf"),
    include_bytes!("../assets/fonts/OpenMono-Bold.ttf"),
    include_bytes!("../assets/fonts/KatagamiSans[wght].ttf"),
    include_bytes!("../assets/fonts/KatagamiMono[wght].ttf"),
    include_bytes!("../assets/fonts/Geist[wght].ttf"),
    include_bytes!("../assets/fonts/GeistMono[wght].ttf"),
    include_bytes!("../assets/fonts/PaperMono[wght].ttf"),
];

/// Builds the Rune [`AppSpec`] for `SlatApp`.
pub fn app_spec(init: fn() -> SlatApp) -> AppSpec<SlatApp> {
    AppSpec {
        min_size: Some((720.0, 480.0)),
        fonts: UI_FONTS,
        families: (UI_FONT_FAMILY, UI_FONT_FAMILY),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Slat", (1360.0, 860.0), init, view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine_host::MockEngineHost;
    use rune::{App, Env, Mods};
    use slat_deadbolt::MockDeadboltBackend;
    use slat_ipc::EditCommand;
    use tempfile::TempDir;

    fn make_test_app(db_path: &std::path::Path) -> SlatApp {
        let rt = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap(),
        );
        let store = Store::open(db_path).unwrap();
        let engine = Box::new(MockEngineHost::new());
        let deadbolt: Arc<dyn DeadboltBackend> =
            Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
        SlatApp::with_backends(rt, Config::default(), store, engine, deadbolt)
    }

    #[test]
    fn headless_workspace_strip_tile_omnibar_find_and_restore_zero_overflow() {
        let tmp = TempDir::new().unwrap();
        let db_path = tmp.path().join("slat.db");

        {
            let app_state = make_test_app(&db_path);
            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app_state)
                .headless_runtime((1280.0, 800.0), Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);
            assert!(
                rt.overflow_warnings().is_empty(),
                "initial strip overflows: {:?}",
                rt.overflow_warnings()
            );

            // Open 5 more slats (6 total) and toggle Tile mode -> sliding 4-slat window + pill.
            rt.update(|app, _tx| {
                for i in 2..=6 {
                    app.open_slat(&format!("https://page-{i}.example.com"));
                }
                app.dispatch_action(Action::ToggleLayoutMode);
            });
            rt.frame(1.0 / 60.0);
            assert!(
                rt.overflow_warnings().is_empty(),
                "tile 6 slats overflows: {:?}",
                rt.overflow_warnings()
            );
            assert_eq!(
                rt.state.workspace.active_space().layout_mode,
                LayoutMode::Tile
            );

            // Open Omnibar, run :space new Research, open Find bar, and add a DownloadToast.
            rt.key(KeyEvent {
                key: Key::Command('l'),
                mods: Mods {
                    cmd: true,
                    ..Mods::NONE
                },
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.omnibar.open);
            let (ox, _oy) = rt.find("omnibar-dialog").expect("omnibar-dialog laid out");
            assert!(
                (ox - 1280.0 * 0.5).abs() < 2.0,
                "omnibar should be horizontally centered at 640.0, got {ox}"
            );
            assert!(rt.overflow_warnings().is_empty());

            rt.update(|app, _tx| {
                app.submit_omnibar(":space new Research");
                app.dispatch_action(Action::OpenFind);
                app.downloads.push(DownloadToast {
                    download_id: 1,
                    filename: "slat-build.dmg".to_string(),
                    url: "https://example.com/slat-build.dmg".to_string(),
                    received_bytes: 1024,
                    total_bytes: Some(2048),
                    done: false,
                    success: false,
                    path: None,
                    error: None,
                });
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.workspace.spaces.len(), 2);
            assert!(rt.overflow_warnings().is_empty());

            rt.update(|app, _tx| {
                app.flush_persistence();
            });
        }

        // Restore from the same SQLite DB and verify spaces/slats survived.
        let restored = make_test_app(&db_path);
        assert_eq!(restored.workspace.spaces.len(), 2);
        assert_eq!(restored.workspace.active_space().name, "Research");
    }

    #[test]
    fn headless_hint_mode_key_routing_and_deadbolt_ui_zero_overflow() {
        let rt_tokio = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        );
        let store = Store::open_in_memory().unwrap();
        let mock_deadbolt = Arc::new(MockDeadboltBackend::new(VaultStatus::Locked {
            touch_id_ready: true,
        }));
        mock_deadbolt.seed_login(
            slat_deadbolt::MockLogin::new(
                "personal:1",
                "GitHub",
                "https://github.com/login",
                "chris",
                "hunter2",
            )
            .with_otp("654321"),
        );
        let deadbolt: Arc<dyn DeadboltBackend> = mock_deadbolt.clone();
        let mut app_state = SlatApp::with_backends(
            Arc::clone(&rt_tokio),
            Config::default(),
            store,
            Box::new(MockEngineHost::new()),
            deadbolt,
        );
        app_state.navigate_focused("https://github.com/login");
        let focused_slat = app_state.workspace.active_space().focused_slat.unwrap();

        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app_state)
            .headless_runtime((1280.0, 800.0), Env::new(true, 2.0));
        rt.frame(1.0 / 60.0);

        // 1. Hint mode (`f`) -> HintsScanned -> prefix/backspace/exact match -> ActivateHint.
        rt.key(KeyEvent {
            key: Key::Text("f".to_string()),
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.input_mode, InputMode::Hint);
        assert!(rt.state.hint_session.is_some());
        assert!(rt.overflow_warnings().is_empty());

        let label = rt.state.hint_session.as_ref().unwrap().entries[0]
            .label
            .clone();
        for ch in label.chars() {
            rt.key(KeyEvent {
                key: Key::Text(ch.to_string()),
                mods: Mods::NONE,
            });
        }
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.input_mode, InputMode::Normal);

        // 2. SlatInputFocus auto-yield -> Esc blurs back to Normal; PassThrough (`i` / `Esc`).
        rt.update(|app, _tx| {
            app.engine.drain_events();
        });
        // Simulate SlatInputFocus { focused: true }
        rt.state
            .workspace
            .slat_mut(focused_slat)
            .unwrap()
            .input_focused = true;
        rt.state.input_mode = InputMode::WebInput;
        rt.key(KeyEvent {
            key: Key::Text("j".to_string()),
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.input_mode, InputMode::WebInput);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.input_mode, InputMode::Normal);

        // Pass-through mode (`i` -> `Esc`)
        rt.key(KeyEvent {
            key: Key::Text("i".to_string()),
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.input_mode, InputMode::PassThrough);
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.input_mode, InputMode::Normal);

        // 3. Deadbolt picker: Locked (Touch ID) -> unlock -> Ready -> logins loaded -> fill.
        rt.update(|app, _tx| {
            app.navigate_focused("https://github.com/login");
            app.drain_engine_events();
        });
        rt.key(KeyEvent {
            key: Key::Command('p'),
            mods: Mods {
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.deadbolt_picker.open);
        let (dx, dy) = rt
            .find("deadbolt-picker-dialog")
            .expect("deadbolt-picker-dialog laid out");
        assert!(
            (dx - 1280.0 * 0.5).abs() < 2.0 && (dy - 800.0 * 0.5).abs() < 2.0,
            "deadbolt picker should be centered at (640, 400), got ({dx}, {dy})"
        );
        assert!(matches!(
            rt.state.vault_status,
            VaultStatus::Locked {
                touch_id_ready: true
            }
        ));
        assert!(rt.overflow_warnings().is_empty());

        // Press Enter in Locked state triggers unlock().
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::NONE,
        });
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
            if rt.state.vault_status == VaultStatus::Ready
                && !rt.state.deadbolt_picker.logins.is_empty()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(rt.state.vault_status, VaultStatus::Ready);
        assert_eq!(rt.state.deadbolt_picker.logins.len(), 1);
        assert!(rt.overflow_warnings().is_empty());

        // Press Enter to fill credentials into CEF.
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::NONE,
        });
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
            if !rt.state.deadbolt_picker.open {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!rt.state.deadbolt_picker.open);

        // 4. LoginSubmitted -> Save login banner -> zero overflow warnings.
        rt.update(|app, _tx| {
            app.check_submitted_login(
                focused_slat,
                "https://github.com".to_string(),
                "https://github.com/login".to_string(),
                "GitHub".to_string(),
                "newuser".to_string(),
                "newpass".to_string(),
            );
        });
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
            if rt.state.save_banner.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(rt.state.save_banner.is_some());
        assert!(rt.overflow_warnings().is_empty());
    }

    #[test]
    fn headless_help_cheatsheet_zero_overflow_wide_and_narrow() {
        for size in [(1280.0, 800.0), (720.0, 480.0)] {
            let tmp = TempDir::new().unwrap();
            let db_path = tmp.path().join("slat.db");
            let app_state = make_test_app(&db_path);
            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app_state)
                .headless_runtime(size, Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);

            rt.key(KeyEvent {
                key: Key::Text("?".to_string()),
                mods: Mods {
                    shift: true,
                    ..Mods::NONE
                },
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.help_open);
            assert_eq!(rt.state.input_mode, InputMode::Help);
            let (hx, hy) = rt
                .find("help-overlay-dialog")
                .expect("help-overlay-dialog laid out");
            assert!(
                (hx - size.0 * 0.5).abs() < 2.0 && (hy - size.1 * 0.5).abs() < 2.0,
                "help overlay should be centered at {:?}, got ({hx}, {hy})",
                (size.0 * 0.5, size.1 * 0.5)
            );
            assert!(
                rt.overflow_warnings().is_empty(),
                "help overlay overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // `?` again closes the overlay back to Normal.
            rt.key(KeyEvent {
                key: Key::Text("?".to_string()),
                mods: Mods {
                    shift: true,
                    ..Mods::NONE
                },
            });
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.help_open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);

            // `:help` opens it and `Escape` closes it.
            rt.update(|app, _tx| app.submit_omnibar(":help"));
            rt.frame(1.0 / 60.0);
            assert!(rt.state.help_open);
            assert_eq!(rt.state.input_mode, InputMode::Help);
            let (hx, hy) = rt
                .find("help-overlay-dialog")
                .expect("help-overlay-dialog laid out");
            assert!(
                (hx - size.0 * 0.5).abs() < 2.0 && (hy - size.1 * 0.5).abs() < 2.0,
                "help overlay should be centered at {:?}, got ({hx}, {hy})",
                (size.0 * 0.5, size.1 * 0.5)
            );
            assert!(
                rt.overflow_warnings().is_empty(),
                "help overlay via :help overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::NONE,
            });
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.help_open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);
        }
    }

    #[test]
    fn headless_passkey_create_get_conditional_and_cancel_zero_overflow() {
        for size in [(1280.0, 800.0), (720.0, 480.0)] {
            let tmp = TempDir::new().unwrap();
            let db_path = tmp.path().join("slat.db");
            let rt_tokio = Arc::new(
                Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .unwrap(),
            );
            let store = Store::open(&db_path).unwrap();
            let engine = MockEngineHost::new();
            let sent_log = engine.sent_log();
            let incoming = engine.incoming_handle();
            let mock_deadbolt = Arc::new(MockDeadboltBackend::new(VaultStatus::Locked {
                touch_id_ready: true,
            }));
            let deadbolt: Arc<dyn DeadboltBackend> = Arc::clone(&mock_deadbolt) as _;
            let app_state = SlatApp::with_backends(
                rt_tokio,
                Config::default(),
                store,
                Box::new(engine),
                deadbolt,
            );
            let focused_slat = app_state.workspace.active_space().focused_slat.unwrap();

            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app_state)
                .headless_runtime(size, Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);

            // 0. Capabilities: ready=true when Locked, ready=false when NotRunning.
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::PasskeyCapabilitiesRequested {
                    slat_id: focused_slat,
                    request_id: 9,
                    origin: "https://github.com".into(),
                });
            rt.frame(1.0 / 60.0);
            assert!(sent_log.lock().unwrap().iter().any(|m| {
                matches!(
                    m,
                    HostMsg::PasskeyReply {
                        request_id: 9,
                        reply: PasskeyReplyPayload::Capabilities { ready: true },
                        ..
                    }
                )
            }));
            rt.update(|app, _tx| app.vault_status = VaultStatus::NotRunning);
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::PasskeyCapabilitiesRequested {
                    slat_id: focused_slat,
                    request_id: 8,
                    origin: "https://github.com".into(),
                });
            rt.frame(1.0 / 60.0);
            assert!(sent_log.lock().unwrap().iter().any(|m| {
                matches!(
                    m,
                    HostMsg::PasskeyReply {
                        request_id: 8,
                        reply: PasskeyReplyPayload::Capabilities { ready: false },
                        ..
                    }
                )
            }));
            rt.update(|app, _tx| {
                app.vault_status = VaultStatus::Locked {
                    touch_id_ready: true,
                }
            });

            // 1. Create Passkey while Locked -> Touch ID unlock -> confirm -> Created reply.
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::PasskeyCreateRequested {
                    slat_id: focused_slat,
                    request_id: 10,
                    origin: "https://github.com".into(),
                    rp_id: Some("github.com".into()),
                    challenge: "Y2hhbGxlbmdl".into(),
                    user_id: "dXNlci0x".into(),
                    user_name: "octocat".into(),
                    user_display_name: "The Octocat".into(),
                    algorithms: Some(vec![Some(-7)]),
                    exclude: vec![],
                    user_verification: Some("required".into()),
                    attachment: Some("platform".into()),
                    attestation: Some("none".into()),
                    has_unsupported_extensions: false,
                });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.passkey_prompt.open);
            assert_eq!(rt.state.input_mode, InputMode::PasskeyPrompt);
            let (px, py) = rt
                .find("passkey-prompt-dialog")
                .expect("passkey-prompt-dialog laid out");
            assert!(
                (px - size.0 * 0.5).abs() < 2.0 && (py - size.1 * 0.5).abs() < 2.0,
                "passkey prompt should be centered at {:?}, got ({px}, {py})",
                (size.0 * 0.5, size.1 * 0.5)
            );
            assert!(
                rt.overflow_warnings().is_empty(),
                "locked passkey prompt overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Press Enter -> Touch ID unlocks vault.
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::NONE,
            });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
                if rt.state.vault_status == VaultStatus::Ready && !rt.state.passkey_prompt.loading {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(rt.state.vault_status, VaultStatus::Ready);
            assert!(
                rt.overflow_warnings().is_empty(),
                "ready create prompt overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Press Enter -> Create Passkey in Deadbolt.
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::NONE,
            });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
                if !rt.state.passkey_prompt.open {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(!rt.state.passkey_prompt.open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);
            assert!(sent_log.lock().unwrap().iter().any(|m| {
                matches!(
                    m,
                    HostMsg::PasskeyReply {
                        request_id: 10,
                        reply: PasskeyReplyPayload::Created(_),
                        ..
                    }
                )
            }));

            // 2. Modal Get Passkey -> lists newly saved passkey -> Enter signs assertion.
            sent_log.lock().unwrap().clear();
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::PasskeyGetRequested {
                    slat_id: focused_slat,
                    request_id: 11,
                    origin: "https://github.com".into(),
                    rp_id: Some("github.com".into()),
                    challenge: "Y2hhbGxlbmdl".into(),
                    allow: None,
                    user_verification: Some("preferred".into()),
                    mediation: None,
                    has_unsupported_extensions: false,
                });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
                if let PasskeyPromptKind::Get { passkeys, .. } = &rt.state.passkey_prompt.kind
                    && !passkeys.is_empty()
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(rt.state.passkey_prompt.open);
            assert!(
                rt.overflow_warnings().is_empty(),
                "get passkey prompt overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::NONE,
            });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
                if !rt.state.passkey_prompt.open {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(sent_log.lock().unwrap().iter().any(|m| {
                matches!(
                    m,
                    HostMsg::PasskeyReply {
                        request_id: 11,
                        reply: PasskeyReplyPayload::Assertion(_),
                        ..
                    }
                )
            }));

            // 3. Conditional mediation stays silent until Cmd+Shift+P, then completes on Enter.
            rt.update(|app, _tx| {
                app.navigate_focused("https://github.com/login");
                app.drain_engine_events();
            });
            sent_log.lock().unwrap().clear();
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::PasskeyGetRequested {
                    slat_id: focused_slat,
                    request_id: 12,
                    origin: "https://github.com".into(),
                    rp_id: Some("github.com".into()),
                    challenge: "Y2hhbGxlbmdl".into(),
                    allow: None,
                    user_verification: Some("preferred".into()),
                    mediation: Some("conditional".into()),
                    has_unsupported_extensions: false,
                });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
                if rt
                    .state
                    .conditional_passkeys
                    .get(&focused_slat)
                    .is_some_and(|c| c.loaded && !c.passkeys.is_empty())
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(!rt.state.passkey_prompt.open);
            rt.key(KeyEvent {
                key: Key::Command('p'),
                mods: Mods {
                    cmd: true,
                    shift: true,
                    ..Mods::NONE
                },
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.deadbolt_picker.open);
            assert!(rt.overflow_warnings().is_empty());

            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::NONE,
            });
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
                if !rt.state.deadbolt_picker.open {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(sent_log.lock().unwrap().iter().any(|m| {
                matches!(
                    m,
                    HostMsg::PasskeyReply {
                        request_id: 12,
                        reply: PasskeyReplyPayload::Assertion(_),
                        ..
                    }
                )
            }));

            // 4. Esc cancels modal prompt cleanly with NotAllowedError.
            sent_log.lock().unwrap().clear();
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::PasskeyGetRequested {
                    slat_id: focused_slat,
                    request_id: 13,
                    origin: "https://github.com".into(),
                    rp_id: Some("github.com".into()),
                    challenge: "Y2hhbGxlbmdl".into(),
                    allow: None,
                    user_verification: Some("preferred".into()),
                    mediation: None,
                    has_unsupported_extensions: false,
                });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.passkey_prompt.open);
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::NONE,
            });
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.passkey_prompt.open);
            assert!(sent_log.lock().unwrap().iter().any(|m| {
                matches!(
                    m,
                    HostMsg::PasskeyReply {
                        request_id: 13,
                        reply: PasskeyReplyPayload::Error { name, .. },
                        ..
                    } if name == "NotAllowedError"
                )
            }));
        }
    }

    #[test]
    fn app_spec_bundles_openmono_ui_font() {
        let spec = app_spec(|| unreachable!());
        assert_eq!(spec.families, ("OpenMono", "OpenMono"));
        assert_eq!(spec.fonts.len(), 9);
        for font in spec.fonts {
            assert!(!font.is_empty());
            assert_eq!(&font[..4], &[0x00, 0x01, 0x00, 0x00]);
        }
    }

    #[test]
    fn app_icon_icns_is_valid_and_accepted_by_rune() {
        assert!(crate::APP_ICON_ICNS.starts_with(b"icns"));
        assert!(crate::APP_ICON_ICNS.len() > 1024);
        assert!(crate::install_app_icon().is_ok());
        let _ = rune::set_app_icon_choice(rune::AppIcon::Bundle);
    }

    #[test]
    fn passkey_create_accepts_direct_attestation_and_opens_modal() {
        let tmp = TempDir::new().unwrap();
        let db = tmp.path().join("slat-passkey-direct.db");
        let rt_tokio = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap(),
        );
        let store = Store::open(&db).unwrap();
        let engine = MockEngineHost::new();
        let sent_log = engine.sent_log();
        let incoming = engine.incoming_handle();
        let deadbolt: Arc<dyn DeadboltBackend> =
            Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
        let app = SlatApp::with_backends(
            rt_tokio,
            Config::default(),
            store,
            Box::new(engine),
            deadbolt,
        );
        let slat_id = app.workspace.active_space().focused_slat.unwrap();

        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app)
            .headless_runtime((1280.0, 800.0), Env::default());

        incoming
            .lock()
            .unwrap()
            .push_back(EngineMsg::PasskeyCreateRequested {
                slat_id,
                request_id: 42,
                origin: "https://github.com".into(),
                rp_id: Some("github.com".into()),
                challenge: "Y2hhbGxlbmdl".into(),
                user_id: "dXNlci0x".into(),
                user_name: "octocat".into(),
                user_display_name: "The Octocat".into(),
                algorithms: Some(vec![Some(-7), Some(-257)]),
                exclude: vec!["ZXhpc3Rpbmc".into()],
                user_verification: Some("preferred".into()),
                attachment: None,
                attestation: Some("direct".into()),
                has_unsupported_extensions: false,
            });
        rt.frame(1.0 / 60.0);

        assert!(rt.state.passkey_prompt.open);
        assert_eq!(rt.state.input_mode, InputMode::PasskeyPrompt);
        assert!(matches!(
            rt.state.passkey_prompt.kind,
            PasskeyPromptKind::Create { ref exclude, .. } if exclude == &vec!["ZXhpc3Rpbmc".to_string()]
        ));
        assert!(rt.overflow_warnings().is_empty());

        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::NONE,
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            if !rt.state.passkey_prompt.open {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        assert!(sent_log.lock().unwrap().iter().any(|m| {
            matches!(
                m,
                HostMsg::PasskeyReply {
                    request_id: 42,
                    reply: PasskeyReplyPayload::Created(_),
                    ..
                }
            )
        }));
    }

    #[test]
    fn headless_settings_panel_tabs_persistence_and_zero_overflow_wide_and_narrow() {
        let cmd = Mods {
            cmd: true,
            ..Mods::NONE
        };
        for size in [(1280.0, 800.0), (720.0, 480.0)] {
            let tmp = TempDir::new().unwrap();
            let db_path = tmp.path().join("slat-settings.db");
            let cfg_path = tmp.path().join("config.toml");
            let mut app = make_test_app(&db_path);
            app.set_config_path(Some(cfg_path.clone()));

            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app)
                .headless_runtime(size, Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);
            assert!(
                rt.overflow_warnings().is_empty(),
                "initial frame overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Open Settings via Cmd+,
            rt.key(KeyEvent {
                key: Key::Command(','),
                mods: cmd,
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.settings.open);
            assert_eq!(rt.state.input_mode, InputMode::Settings);
            assert_eq!(rt.state.settings.tab, SettingsTab::General);
            let (sx, sy) = rt
                .find("settings-dialog")
                .expect("settings-dialog laid out");
            assert!(
                (sx - size.0 * 0.5).abs() < 2.0 && (sy - size.1 * 0.5).abs() < 2.0,
                "settings dialog should be centered at {:?}, got ({sx}, {sy})",
                (size.0 * 0.5, size.1 * 0.5)
            );
            assert!(
                rt.overflow_warnings().is_empty(),
                "settings General tab overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Update settings on General tab and verify persistence.
            rt.update(|app, _tx| {
                app.set_search_engine_url("https://kagi.com/search?q={query}");
                app.set_default_new_slat_url("about:blank");
            });
            rt.frame(1.0 / 60.0);
            assert!(
                rt.overflow_warnings().is_empty(),
                "settings General save overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Switch to Appearance tab, verify font, font size (Large), accent, padding, gap, and radius.
            rt.update(|app, tx| {
                app.set_settings_tab(SettingsTab::Appearance);
                app.set_theme_mode(ThemeMode::Dark);
                app.set_accent_color(AccentColor::Emerald);
                app.set_ui_font(UiFont::Katagami, Some(tx));
                app.set_font_size(UiFontSize::Large);
                app.set_window_padding(WindowPadding::Cozy);
                app.set_slat_gap(SlatGap::Wide);
                app.set_corner_radius(CornerRadius::Soft);
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.settings.tab, SettingsTab::Appearance);
            assert!(
                rt.overflow_warnings().is_empty(),
                "settings Appearance tab overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            let (vw, vh, _) = rt.state.last_viewport;
            let (rects, _) = rt.state.active_layout_rects(vw, vh);
            assert_eq!(rects.len(), 1);
            assert_eq!(rects[0].x, 12.0);
            assert_eq!(rects[0].y, 12.0);

            for font in [
                UiFont::Geist,
                UiFont::GeistMono,
                UiFont::PaperMono,
                UiFont::OpenMono,
            ] {
                rt.update(|app, tx| {
                    app.set_ui_font(font, Some(tx));
                });
                rt.frame(1.0 / 60.0);
                assert!(
                    rt.overflow_warnings().is_empty(),
                    "settings Appearance overflow with {font:?} + Large at {size:?}: {:?}",
                    rt.overflow_warnings()
                );
            }

            // Switch to Privacy tab, toggle auto_update_filters & Widevine path.
            rt.update(|app, _tx| {
                app.set_settings_tab(SettingsTab::Privacy);
                app.toggle_auto_update_filters();
                app.settings.widevine_path_input = TextEdit::new("/tmp/WidevineCdm");
                app.save_widevine_path_from_settings();
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.settings.tab, SettingsTab::Privacy);
            assert!(
                rt.overflow_warnings().is_empty(),
                "settings Privacy tab overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Switch to Deadbolt tab.
            rt.update(|app, _tx| {
                app.set_settings_tab(SettingsTab::Deadbolt);
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.settings.tab, SettingsTab::Deadbolt);
            assert!(
                rt.overflow_warnings().is_empty(),
                "settings Deadbolt tab overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            let saved = Config::load_or_default(&cfg_path);
            assert_eq!(saved.theme, ThemeMode::Dark);
            assert_eq!(saved.ui_font, UiFont::OpenMono);
            assert_eq!(saved.font_size, UiFontSize::Large);
            assert_eq!(saved.accent_color, AccentColor::Emerald);
            assert_eq!(saved.window_padding, WindowPadding::Cozy);
            assert_eq!(saved.slat_gap, SlatGap::Wide);
            assert_eq!(saved.corner_radius, CornerRadius::Soft);
            assert_eq!(saved.search_engine_url, "https://kagi.com/search?q={query}");
            assert_eq!(saved.default_new_slat_url, "about:blank");
            assert!(saved.auto_update_filters);
            assert_eq!(
                saved.widevine_cdm_path,
                Some(PathBuf::from("/tmp/WidevineCdm"))
            );

            // Reset defaults persists cleanly and Escape closes.
            rt.update(|app, tx| {
                app.reset_settings_to_defaults(Some(tx));
            });
            rt.frame(1.0 / 60.0);
            let reset = Config::load_or_default(&cfg_path);
            assert_eq!(reset, Config::default());
            let (rects_reset, _) = rt.state.active_layout_rects(vw, vh);
            assert_eq!(rects_reset[0].x, 0.0);
            assert_eq!(rects_reset[0].y, 0.0);

            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::NONE,
            });
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.settings.open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);

            // Re-open via :settings command and toggle closed via Cmd+,
            rt.update(|app, _tx| {
                app.submit_omnibar(":settings");
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.settings.open);
            assert_eq!(rt.state.input_mode, InputMode::Settings);

            rt.key(KeyEvent {
                key: Key::Command(','),
                mods: cmd,
            });
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.settings.open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);
        }
    }

    #[test]
    fn headless_ui_pointer_clicks_work_in_settings_and_space_rail() {
        let tmp = TempDir::new().unwrap();
        let db_path = tmp.path().join("slat-clicks.db");
        let cfg_path = tmp.path().join("config.toml");
        let mut app = make_test_app(&db_path);
        app.set_config_path(Some(cfg_path.clone()));

        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app)
            .headless_runtime((1280.0, 800.0), Env::new(true, 2.0));
        rt.frame(1.0 / 60.0);

        rt.click("settings-pill");
        assert!(rt.state.settings.open);
        assert_eq!(rt.state.input_mode, InputMode::Settings);

        rt.click("settings-search-kagi");
        assert_eq!(
            rt.state.config.search_engine_url,
            "https://kagi.com/search?q={query}"
        );

        rt.click("settings-tab-appearance");
        assert_eq!(rt.state.settings.tab, SettingsTab::Appearance);

        rt.click("settings-preset-neo-tokyo");
        assert_eq!(rt.state.config.theme_preset, ThemePreset::NeoTokyo);

        rt.click("settings-theme-dark");
        assert_eq!(rt.state.config.theme, ThemeMode::Dark);

        rt.click("settings-accent-emerald");
        assert_eq!(rt.state.config.accent_color, AccentColor::Emerald);

        let (sx, sy) = rt.find("settings-content-scroll").unwrap();
        rt.set_wheel_glide(false);
        rt.wheel(sx, sy, -220.0);
        rt.frame(1.0 / 60.0);

        rt.click("settings-font-paper-mono");
        assert_eq!(rt.state.config.ui_font, UiFont::PaperMono);

        rt.click("settings-fontsize-large");
        assert_eq!(rt.state.config.font_size, UiFontSize::Large);

        rt.wheel(sx, sy, -320.0);
        rt.frame(1.0 / 60.0);

        rt.click("settings-rail-left");
        assert_eq!(rt.state.config.rail_position, RailPosition::Left);

        rt.click("settings-padding-cozy");
        assert_eq!(rt.state.config.window_padding, WindowPadding::Cozy);

        rt.click("settings-gap-wide");
        assert_eq!(rt.state.config.slat_gap, SlatGap::Wide);

        rt.click("settings-radius-soft");
        assert_eq!(rt.state.config.corner_radius, CornerRadius::Soft);

        rt.click("settings-rail-top");
        assert_eq!(rt.state.config.rail_position, RailPosition::Top);

        rt.click("settings-tab-privacy");
        assert_eq!(rt.state.settings.tab, SettingsTab::Privacy);

        rt.click("settings-auto-filters-toggle");
        assert!(rt.state.config.auto_update_filters);

        rt.click("settings-tab-deadbolt");
        assert_eq!(rt.state.settings.tab, SettingsTab::Deadbolt);

        rt.click("settings-close-btn");
        assert!(!rt.state.settings.open);
        assert_eq!(rt.state.input_mode, InputMode::Normal);

        rt.click("help-pill");
        assert!(rt.state.help_open);
        assert_eq!(rt.state.input_mode, InputMode::Help);

        rt.click("help-close-btn");
        assert!(!rt.state.help_open);
        assert_eq!(rt.state.input_mode, InputMode::Normal);
    }

    #[test]
    fn headless_space_manager_crud_container_reorder_move_slat_and_zero_overflow() {
        for size in [(1280.0_f32, 800.0_f32), (720.0, 480.0)] {
            let tmp = TempDir::new().unwrap();
            let db_path = tmp.path().join("slat-spaces.db");
            let rt_tokio = Arc::new(
                Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .unwrap(),
            );
            let store = Store::open(&db_path).unwrap();
            let engine = MockEngineHost::new();
            let sent_log = engine.sent_log();
            let deadbolt: Arc<dyn DeadboltBackend> =
                Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
            let app = SlatApp::with_backends(
                Arc::clone(&rt_tokio),
                Config::default(),
                store,
                Box::new(engine),
                deadbolt,
            );

            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app)
                .headless_runtime(size, Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);
            assert!(rt.overflow_warnings().is_empty());

            let main_id = rt.state.workspace.spaces[0].id;

            // Open Create modal via `+` rail button.
            rt.click("space-new-btn");
            assert!(rt.state.space_manager.open);
            assert_eq!(rt.state.input_mode, InputMode::SpaceManager);
            assert_eq!(rt.state.space_manager.mode, SpaceManagerMode::Create);
            assert!(
                rt.overflow_warnings().is_empty(),
                "space manager Create overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            rt.update(|app, _tx| {
                app.space_manager.new_name_input = TextEdit::new("Work");
            });
            rt.click("space-mgr-new-container-isolated");
            rt.frame(1.0 / 60.0);
            assert!(rt.overflow_warnings().is_empty());

            let (cx, cy) = rt.find("space-mgr-pane-create").unwrap();
            rt.set_wheel_glide(false);
            rt.wheel(cx, cy, -160.0);
            rt.frame(1.0 / 60.0);

            rt.click("space-mgr-create-submit");
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.workspace.spaces.len(), 2);
            let work_id = rt.state.workspace.active_space;
            assert_ne!(work_id, main_id);
            assert_eq!(
                rt.state.workspace.space(work_id).unwrap().container,
                SpaceContainer::Isolated("work".into())
            );
            let work_slat_id = rt.state.workspace.active_space().focused_slat.unwrap();
            assert!(
                sent_log.lock().unwrap().iter().any(|m| matches!(
                    m,
                    HostMsg::CreateSlat {
                        slat_id,
                        container_id: Some(cid),
                        ..
                    } if *slat_id == work_slat_id && cid == "work"
                )),
                "expected CreateSlat with isolated container 'work'"
            );
            assert!(rt.overflow_warnings().is_empty());

            // Rename selected Space in Manage mode.
            rt.update(|app, _tx| {
                app.space_manager.name_input = TextEdit::new("Engineering");
            });
            rt.click("space-mgr-save-btn");
            rt.frame(1.0 / 60.0);
            assert_eq!(
                rt.state.workspace.space(work_id).unwrap().name,
                "Engineering"
            );

            // Reorder `"Engineering"` left to index 0.
            rt.click("space-mgr-move-up");
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.workspace.spaces[0].id, work_id);
            assert_eq!(rt.state.workspace.spaces[1].id, main_id);

            // Scroll Manage pane if needed and move focused Slat to Main (cross-container recreate).
            sent_log.lock().unwrap().clear();
            let (sx, sy) = rt.find("space-mgr-content-scroll").unwrap();
            rt.set_wheel_glide(false);
            rt.wheel(sx, sy, -260.0);
            rt.frame(1.0 / 60.0);
            rt.click(&format!("space-mgr-move-slat-to-{}", main_id.0));
            rt.frame(1.0 / 60.0);
            assert!(rt.state.workspace.space(work_id).unwrap().slats.is_empty());
            assert!(
                rt.state
                    .workspace
                    .space(main_id)
                    .unwrap()
                    .slats
                    .iter()
                    .any(|s| s.id == work_slat_id)
            );
            assert!(
                sent_log.lock().unwrap().iter().any(|m| matches!(
                    m,
                    HostMsg::CreateSlat {
                        slat_id,
                        container_id: None,
                        ..
                    } if *slat_id == work_slat_id
                )),
                "expected moved slat to recreate under Shared container"
            );

            // Two-step delete `"Engineering"`.
            let (sx, sy) = rt.find("space-mgr-content-scroll").unwrap();
            rt.wheel(sx, sy, -240.0);
            rt.frame(1.0 / 60.0);
            rt.click("space-mgr-delete-btn");
            rt.frame(1.0 / 60.0);
            assert!(rt.state.space_manager.confirm_delete);
            let (sx, sy) = rt.find("space-mgr-content-scroll").unwrap();
            rt.wheel(sx, sy, -120.0);
            rt.frame(1.0 / 60.0);
            rt.click("space-mgr-delete-confirm");
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.workspace.spaces.len(), 1);
            assert_eq!(rt.state.workspace.active_space, main_id);
            assert!(!rt.state.delete_space_by_id(main_id));

            // Recreate one more Space and close via `···` / close button to test persistence.
            rt.click("space-mgr-footer-new");
            rt.update(|app, _tx| {
                app.space_manager.new_name_input = TextEdit::new("Design");
            });
            rt.click("space-mgr-create-submit");
            rt.click("space-mgr-close-btn");
            assert!(!rt.state.space_manager.open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);

            // Re-open Manage directly via top-rail `···` button and verify zero overflow.
            rt.click("space-manage-btn");
            assert!(rt.state.space_manager.open);
            assert_eq!(rt.state.space_manager.mode, SpaceManagerMode::Manage);
            assert!(
                rt.overflow_warnings().is_empty(),
                "space manager Manage overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::NONE,
            });
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.space_manager.open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);

            rt.update(|app, _tx| app.flush_persistence());
            drop(rt);

            let reloaded = Store::open(&db_path)
                .unwrap()
                .load_workspace()
                .unwrap()
                .unwrap();
            assert_eq!(reloaded.spaces.len(), 2);
            assert_eq!(reloaded.spaces[1].name, "Design");
        }
    }

    #[test]
    fn headless_context_menu_actions_keyboard_and_edge_clamping_zero_overflow() {
        for size in [(1280.0_f32, 800.0_f32), (720.0, 480.0)] {
            let tmp = TempDir::new().unwrap();
            let db_path = tmp.path().join("slat-ctx-menu.db");
            let rt_tokio = Arc::new(
                Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .unwrap(),
            );
            let store = Store::open(&db_path).unwrap();
            let engine = MockEngineHost::new();
            let sent_log = engine.sent_log();
            let incoming = engine.incoming_handle();
            let deadbolt: Arc<dyn DeadboltBackend> =
                Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
            let app = SlatApp::with_backends(
                rt_tokio,
                Config::default(),
                store,
                Box::new(engine),
                deadbolt,
            );

            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app)
                .headless_runtime(size, Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);

            let sid = rt.state.workspace.active_space().focused_slat.unwrap();

            // 1. Link + selection right-click near bottom-right corner should clamp cleanly inside window.
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::ContextMenuRequested(ContextMenuContext {
                    slat_id: sid,
                    x: size.0 - 15.0,
                    y: size.1 - 40.0,
                    link_url: Some("https://example.org/guide".into()),
                    src_url: Some("https://example.org/hero.png".into()),
                    has_image: true,
                    selection_text: Some("selected text".into()),
                    is_editable: false,
                    page_url: Some("https://example.org".into()),
                    frame_url: Some("https://example.org".into()),
                    can_go_back: true,
                    can_go_forward: false,
                }));
            rt.frame(1.0 / 60.0);
            assert!(rt.state.context_menu.open);
            assert_eq!(rt.state.input_mode, InputMode::ContextMenu);
            assert!(
                rt.overflow_warnings().is_empty(),
                "context menu overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Navigate down to Copy Link Address and trigger via Enter.
            rt.key(KeyEvent {
                key: Key::Down,
                mods: Mods::NONE,
            });
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::NONE,
            });
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.context_menu.open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);
            assert_eq!(
                rt.state.last_clipboard_copy.as_deref(),
                Some("https://example.org/guide")
            );

            // 2. Open again and click "Open Link in New Slat".
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::ContextMenuRequested(ContextMenuContext {
                    slat_id: sid,
                    x: 120.0,
                    y: 120.0,
                    link_url: Some("https://example.org/next".into()),
                    src_url: None,
                    has_image: false,
                    selection_text: None,
                    is_editable: false,
                    page_url: Some("https://example.org".into()),
                    frame_url: Some("https://example.org".into()),
                    can_go_back: false,
                    can_go_forward: false,
                }));
            rt.frame(1.0 / 60.0);
            rt.click("ctx-menu-item-open-link");
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.workspace.active_space().slats.len(), 2);
            assert_eq!(
                rt.state.workspace.active_space().focused().unwrap().url,
                "https://example.org/next"
            );

            // 3. Editable input right-click exposes Paste -> EditAction::Paste and Deadbolt trigger.
            let sid2 = rt.state.workspace.active_space().focused_slat.unwrap();
            sent_log.lock().unwrap().clear();
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::ContextMenuRequested(ContextMenuContext {
                    slat_id: sid2,
                    x: 80.0,
                    y: 90.0,
                    link_url: None,
                    src_url: None,
                    has_image: false,
                    selection_text: Some("abc".into()),
                    is_editable: true,
                    page_url: Some("https://example.org/login".into()),
                    frame_url: Some("https://example.org/login".into()),
                    can_go_back: false,
                    can_go_forward: false,
                }));
            rt.frame(1.0 / 60.0);
            assert!(rt.overflow_warnings().is_empty());
            rt.click("ctx-menu-item-paste");
            rt.frame(1.0 / 60.0);
            assert!(
                sent_log.lock().unwrap().iter().any(|m| matches!(
                    m,
                    HostMsg::EditAction {
                        slat_id,
                        command: EditCommand::Paste
                    } if *slat_id == sid2
                )),
                "expected HostMsg::EditAction(Paste)"
            );

            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::ContextMenuRequested(ContextMenuContext {
                    slat_id: sid2,
                    x: 80.0,
                    y: 90.0,
                    link_url: None,
                    src_url: None,
                    has_image: false,
                    selection_text: None,
                    is_editable: true,
                    page_url: Some("https://example.org/login".into()),
                    frame_url: Some("https://example.org/login".into()),
                    can_go_back: false,
                    can_go_forward: false,
                }));
            rt.frame(1.0 / 60.0);
            rt.click("ctx-menu-item-deadbolt");
            rt.frame(1.0 / 60.0);
            assert!(rt.state.deadbolt_picker.open);
            assert_eq!(rt.state.input_mode, InputMode::DeadboltPicker);
        }
    }

    #[test]
    fn headless_settings_keybinding_editor_record_conflict_spaceman_guard_and_persist() {
        for size in [(1280.0_f32, 800.0_f32), (720.0, 480.0)] {
            let tmp = TempDir::new().unwrap();
            let db_path = tmp.path().join("slat-kb.db");
            let cfg_path = tmp.path().join("config.toml");
            let mut app = make_test_app(&db_path);
            app.set_config_path(Some(cfg_path.clone()));

            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app)
                .headless_runtime(size, Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);

            rt.click("settings-pill");
            rt.click("settings-tab-keybindings");
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.settings.tab, SettingsTab::Keybindings);
            assert!(
                rt.overflow_warnings().is_empty(),
                "settings Keybindings tab overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Scroll to Modes, Privacy & Deadbolt and start recording for `toggle_shield`.
            let (sx, sy) = rt.find("settings-content-scroll").unwrap();
            rt.set_wheel_glide(false);
            rt.wheel(sx, sy, -1320.0);
            rt.frame(1.0 / 60.0);

            rt.click("settings-kb-record-toggle_shield");
            assert_eq!(rt.state.settings.recording_action, Some("toggle_shield"));

            // Spaceman WM guardrail: Option chords are rejected cleanly.
            rt.key(KeyEvent {
                key: Key::Text("s".into()),
                mods: Mods {
                    alt: true,
                    ..Mods::NONE
                },
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.settings.recording_action, None);
            assert!(
                rt.state
                    .settings
                    .feedback
                    .as_deref()
                    .is_some_and(|f| f.contains("Spaceman"))
            );

            // Record valid key `s` for `toggle_shield` and persist.
            rt.click("settings-kb-record-toggle_shield");
            rt.key(KeyEvent {
                key: Key::Text("s".into()),
                mods: Mods::NONE,
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(
                rt.state
                    .config
                    .keybindings
                    .effective_key_for("toggle_shield"),
                "s"
            );
            assert_eq!(
                Config::load_or_default(&cfg_path)
                    .keybindings
                    .effective_key_for("toggle_shield"),
                "s"
            );

            // Verify `KeyRouter` dispatches `s` as `Action::ToggleShield` once Settings closes.
            rt.click("settings-close-btn");
            rt.frame(1.0 / 60.0);
            assert_eq!(
                rt.state
                    .key_router
                    .route(InputMode::Normal, false, &KeyStroke::bare("s")),
                RouteOutcome::Action(Action::ToggleShield)
            );

            // Re-open Keybindings and reset individual & all shortcuts.
            rt.click("settings-pill");
            rt.click("settings-tab-keybindings");
            let (sx, sy) = rt.find("settings-content-scroll").unwrap();
            rt.wheel(sx, sy, -1320.0);
            rt.frame(1.0 / 60.0);
            rt.click("settings-kb-reset-toggle_shield");
            rt.frame(1.0 / 60.0);
            assert_eq!(
                rt.state
                    .config
                    .keybindings
                    .effective_key_for("toggle_shield"),
                ""
            );

            let (sx, sy) = rt.find("settings-content-scroll").unwrap();
            rt.wheel(sx, sy, 1450.0);
            rt.frame(1.0 / 60.0);
            rt.click("settings-kb-reset-all");
            rt.frame(1.0 / 60.0);
            assert!(rt.state.config.keybindings.bare.is_empty());
            assert!(rt.state.config.keybindings.cmd.is_empty());
        }
    }

    #[test]
    fn headless_downloads_manager_persistence_cancel_retry_clear_and_zero_overflow() {
        for size in [(1280.0_f32, 800.0_f32), (720.0, 480.0)] {
            let tmp = TempDir::new().unwrap();
            let db_path = tmp.path().join("slat-dl.db");
            let rt_tokio = Arc::new(
                Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .unwrap(),
            );
            let store = Store::open(&db_path).unwrap();
            let engine = MockEngineHost::new();
            let sent_log = engine.sent_log();
            let incoming = engine.incoming_handle();
            let deadbolt: Arc<dyn DeadboltBackend> =
                Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
            let app = SlatApp::with_backends(
                Arc::clone(&rt_tokio),
                Config::default(),
                store,
                Box::new(engine),
                deadbolt,
            );

            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app)
                .headless_runtime(size, Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);

            {
                let mut q = incoming.lock().unwrap();
                q.push_back(EngineMsg::DownloadStarted {
                    download_id: 1,
                    url: "https://example.org/active.zip".into(),
                    filename: "active.zip".into(),
                    total_bytes: Some(1000),
                });
                q.push_back(EngineMsg::DownloadProgress {
                    download_id: 1,
                    received_bytes: 500,
                    total_bytes: Some(1000),
                });
                q.push_back(EngineMsg::DownloadStarted {
                    download_id: 2,
                    url: "https://example.org/done.pdf".into(),
                    filename: "done.pdf".into(),
                    total_bytes: Some(2048),
                });
                q.push_back(EngineMsg::DownloadDone {
                    download_id: 2,
                    path: tmp.path().join("done.pdf"),
                    success: true,
                    error: None,
                });
            }
            rt.frame(1.0 / 60.0);
            assert!(rt.overflow_warnings().is_empty());

            // Open Downloads manager via top-rail `Downloads` pill.
            rt.click("downloads-pill");
            rt.frame(1.0 / 60.0);
            assert!(rt.state.downloads_open);
            assert_eq!(rt.state.input_mode, InputMode::Downloads);
            assert_eq!(rt.state.download_history.len(), 2);
            assert!(
                rt.overflow_warnings().is_empty(),
                "downloads manager overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Scroll & cancel active download #1.
            let (sx, sy) = rt.find("downloads-list").unwrap();
            rt.set_wheel_glide(false);
            rt.wheel(sx, sy, -160.0);
            rt.frame(1.0 / 60.0);
            sent_log.lock().unwrap().clear();
            rt.click("download-cancel-1");
            rt.frame(1.0 / 60.0);
            assert!(
                sent_log
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|m| matches!(m, HostMsg::CancelDownload { download_id: 1 }))
            );

            // Retry now-canceled download #1.
            rt.click("download-retry-1");
            rt.frame(1.0 / 60.0);
            assert!(sent_log.lock().unwrap().iter().any(|m| matches!(
                m,
                HostMsg::Navigate { url, .. } if url == "https://example.org/active.zip"
            )));

            // Copy URL on completed download #2 (scroll back up to make it visible if needed).
            let (sx, sy) = rt.find("downloads-list").unwrap();
            rt.wheel(sx, sy, 200.0);
            rt.frame(1.0 / 60.0);
            rt.click("download-copy-2");
            assert_eq!(
                rt.state.last_clipboard_copy.as_deref(),
                Some("https://example.org/done.pdf")
            );

            // Clear finished removes both #1 (Canceled) and #2 (Completed).
            rt.click("downloads-clear-completed");
            rt.frame(1.0 / 60.0);
            assert!(rt.state.download_history.is_empty());

            rt.click("downloads-panel-close");
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.downloads_open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);

            // Add another persisted download and verify it survives SQLite reload.
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::DownloadStarted {
                    download_id: 3,
                    url: "https://example.org/persist.tar.zst".into(),
                    filename: "persist.tar.zst".into(),
                    total_bytes: Some(4096),
                });
            rt.frame(1.0 / 60.0);
            drop(rt);

            let reloaded = Store::open(&db_path).unwrap().list_downloads(50).unwrap();
            assert_eq!(reloaded.len(), 1);
            assert_eq!(reloaded[0].filename, "persist.tar.zst");
        }
    }

    #[test]
    fn headless_devtools_shortcut_command_and_context_menu_inspect() {
        let tmp = TempDir::new().unwrap();
        let db_path = tmp.path().join("slat-devtools.db");
        let rt_tokio = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap(),
        );
        let store = Store::open(&db_path).unwrap();
        let engine = MockEngineHost::new();
        let sent_log = engine.sent_log();
        let incoming = engine.incoming_handle();
        let deadbolt: Arc<dyn DeadboltBackend> =
            Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
        let app = SlatApp::with_backends(
            Arc::clone(&rt_tokio),
            Config::default(),
            store,
            Box::new(engine),
            deadbolt,
        );
        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app)
            .headless_runtime((1280.0, 800.0), Env::new(true, 2.0));
        rt.frame(1.0 / 60.0);

        let focused = rt.state.workspace.active_space().focused_slat.unwrap();
        sent_log.lock().unwrap().clear();

        // 1. Cmd+Shift+I opens an adjacent DevTools OSR Slat for the focused Slat.
        let cmd_shift = Mods {
            cmd: true,
            shift: true,
            ..Mods::NONE
        };
        rt.key(KeyEvent {
            key: Key::Command('i'),
            mods: cmd_shift,
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.is_devtools_open_for(focused));
        let dt_id = rt.state.devtools_by_target[&focused];
        assert!(rt.state.workspace.slat(dt_id).is_some());
        assert!(sent_log.lock().unwrap().iter().any(|m| matches!(
            m,
            HostMsg::OpenDevTools {
                slat_id,
                devtools_slat_id,
                inspect_x: None,
                inspect_y: None,
                ..
            } if *slat_id == focused && *devtools_slat_id == dt_id
        )));

        // 2. Cmd+Shift+I again closes the DevTools Slat and refocuses target.
        sent_log.lock().unwrap().clear();
        rt.key(KeyEvent {
            key: Key::Command('i'),
            mods: cmd_shift,
        });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.is_devtools_open_for(focused));
        assert!(sent_log.lock().unwrap().iter().any(|m| matches!(
            m,
            HostMsg::CloseDevTools { slat_id } if *slat_id == focused
        )));

        // 3. :devtools command opens DevTools again.
        sent_log.lock().unwrap().clear();
        rt.update(|app, _tx| app.submit_omnibar(":devtools"));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.is_devtools_open_for(focused));
        let dt_id_2 = rt.state.devtools_by_target[&focused];
        assert!(sent_log.lock().unwrap().iter().any(|m| matches!(
            m,
            HostMsg::OpenDevTools {
                slat_id,
                devtools_slat_id,
                inspect_x: None,
                inspect_y: None,
                ..
            } if *slat_id == focused && *devtools_slat_id == dt_id_2
        )));

        // 4. Context menu "Inspect Element" reuses the DevTools Slat and sends coordinates.
        incoming
            .lock()
            .unwrap()
            .push_back(EngineMsg::ContextMenuRequested(
                slat_ipc::ContextMenuContext {
                    slat_id: focused,
                    x: 312.0,
                    y: 198.0,
                    link_url: None,
                    src_url: None,
                    selection_text: None,
                    is_editable: false,
                    has_image: false,
                    page_url: Some("https://example.org".to_string()),
                    frame_url: Some("https://example.org".to_string()),
                    can_go_back: false,
                    can_go_forward: false,
                },
            ));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.context_menu.open);
        sent_log.lock().unwrap().clear();
        rt.click("ctx-menu-item-inspect");
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.context_menu.open);
        assert!(sent_log.lock().unwrap().iter().any(|m| matches!(
            m,
            HostMsg::OpenDevTools {
                slat_id,
                devtools_slat_id,
                inspect_x: Some(x),
                inspect_y: Some(y),
                ..
            } if *slat_id == focused
                && *devtools_slat_id == dt_id_2
                && (*x - 312.0).abs() < 1.0
                && (*y - 198.0).abs() < 1.0
        )));

        // 5. Closing the target Slat closes DevTools and clears tracking.
        rt.update(|app, _tx| app.close_slat_by_id(focused));
        assert!(!rt.state.is_devtools_open_for(focused));
    }

    #[test]
    fn headless_bookmarks_and_history_library_omnibar_and_zero_overflow() {
        for size in [(1280.0_f32, 800.0_f32), (720.0, 480.0)] {
            let tmp = TempDir::new().unwrap();
            let db_path = tmp.path().join("slat-library.db");
            let cfg_path = tmp.path().join("config.toml");
            let mut app = make_test_app(&db_path);
            app.set_config_path(Some(cfg_path));
            let sid = app.workspace.active_space().focused_slat.unwrap();
            let _ = app
                .store
                .record_visit("https://docs.rs/slat", "Slat Docs", 200);
            let _ = app
                .store
                .record_visit("https://rust-lang.org", "Rust Lang", 300);

            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app)
                .headless_runtime(size, Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);
            assert!(rt.overflow_warnings().is_empty());

            // Wait until initial MockEngineHost SlatMeta finishes draining, then set URL/title.
            rt.update(|app, _tx| {
                if let Some(slat) = app.workspace.slat_mut(sid) {
                    slat.url = "https://github.com/anomalyco/rune".to_string();
                    slat.title = "Rune Repo".to_string();
                }
            });
            rt.frame(1.0 / 60.0);

            // 1. Bookmark focused page via Cmd+D, then verify header star reflects state.
            rt.key(KeyEvent {
                key: Key::Command('d'),
                mods: Mods::CMD,
            });
            rt.frame(1.0 / 60.0);
            assert!(
                rt.state
                    .is_url_bookmarked("https://github.com/anomalyco/rune"),
                "bookmark missing at {size:?}; notice={:?} mode={:?} urls={:?} focused={:?}",
                rt.state.status_notice,
                rt.state.input_mode,
                rt.state.bookmarked_urls,
                rt.state.workspace.active_space().focused().map(|s| &s.url),
            );

            // 2. Omnibar surfaces matching bookmark entry.
            rt.update(|app, _tx| {
                app.open_omnibar(OmnibarMode::NavigateCurrent, "rune");
            });
            rt.frame(1.0 / 60.0);
            let entries = crate::views::omnibar::build_entries(&rt.state);
            assert!(entries.iter().any(|e| matches!(
                e,
                crate::views::omnibar::OmnibarEntry::Bookmark { url, .. }
                    if url == "https://github.com/anomalyco/rune"
            )));
            assert!(
                rt.overflow_warnings().is_empty(),
                "omnibar bookmarks overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::NONE,
            });
            rt.frame(1.0 / 60.0);

            // 3. Open Bookmarks manager via Cmd+Shift+B, export HTML, and switch to History.
            let cmd_shift = Mods {
                cmd: true,
                shift: true,
                ..Mods::NONE
            };
            rt.key(KeyEvent {
                key: Key::Command('b'),
                mods: cmd_shift,
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.library.open);
            assert_eq!(rt.state.library.tab, LibraryTab::Bookmarks);
            assert_eq!(rt.state.input_mode, InputMode::Library);
            assert!(
                rt.overflow_warnings().is_empty(),
                "library bookmarks overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            rt.click("library-export-html");
            rt.frame(1.0 / 60.0);
            let html_path = tmp.path().join("bookmarks.html");
            assert!(html_path.exists());

            // 4. Switch to History tab via Cmd+Y, delete one URL, then clear all history.
            rt.key(KeyEvent {
                key: Key::Command('y'),
                mods: Mods::CMD,
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.library.tab, LibraryTab::History);
            let hist_before = rt.state.library_history.len();
            assert!(hist_before >= 2);
            assert!(
                rt.overflow_warnings().is_empty(),
                "library history overflow at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            rt.click("library-hist-delete-0");
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.library_history.len(), hist_before - 1);

            rt.click("library-clear-history");
            rt.frame(1.0 / 60.0);
            assert!(rt.state.library_history.is_empty());

            // 5. Switch back to Bookmarks tab, delete bookmark, re-import HTML, close modal.
            rt.click("library-tab-bookmarks");
            rt.frame(1.0 / 60.0);
            let bm_id = rt.state.library_bookmarks[0].id;
            rt.click(&format!("library-bm-delete-{bm_id}"));
            rt.frame(1.0 / 60.0);
            assert!(rt.state.library_bookmarks.is_empty());

            rt.click("library-import-html");
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.library_bookmarks.len(), 1);

            // Click header star on Slat (outside modal after closing Library).
            rt.click("library-panel-close");
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.library.open);
            assert_eq!(rt.state.input_mode, InputMode::Normal);

            rt.click(&format!("slat-bookmark-{}", sid.0));
            rt.frame(1.0 / 60.0);
            assert!(
                !rt.state
                    .is_url_bookmarked("https://github.com/anomalyco/rune")
            );

            // Re-bookmark and verify SQLite persistence across reload.
            rt.click(&format!("slat-bookmark-{}", sid.0));
            rt.frame(1.0 / 60.0);
            drop(rt);

            let reloaded = Store::open(&db_path).unwrap();
            assert!(
                reloaded
                    .is_bookmarked("https://github.com/anomalyco/rune")
                    .unwrap()
            );
        }
    }

    #[test]
    fn headless_updater_check_notify_settings_and_install_zero_overflow() {
        use crate::updater::UpdateRelease;

        let tmp = TempDir::new().unwrap();
        let db_path = tmp.path().join("slat.db");
        let cfg_path = tmp.path().join("config.toml");

        let release = UpdateRelease {
            version: "0.2.0".to_string(),
            tag_name: "v0.2.0".to_string(),
            html_url: "https://github.com/xchrisbailey/slat/releases/tag/v0.2.0".to_string(),
            dmg_name: "Slat-0.2.0-arm64.dmg".to_string(),
            dmg_url: "https://github.com/xchrisbailey/slat/releases/download/v0.2.0/Slat-0.2.0-arm64.dmg".to_string(),
            sha256_url: "https://github.com/xchrisbailey/slat/releases/download/v0.2.0/Slat-0.2.0-arm64.dmg.sha256".to_string(),
            dmg_size_bytes: 120_000_000,
            notes: "Bug fixes".to_string(),
        };
        let mock_updater = Arc::new(MockUpdaterBackend::with_release(release));

        let rt_tokio = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap(),
        );
        let store = Store::open(&db_path).unwrap();
        let engine = MockEngineHost::new();
        let sent_log = engine.sent_log();
        let deadbolt: Arc<dyn DeadboltBackend> =
            Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
        let mut app_state = SlatApp::with_backends(
            rt_tokio,
            Config::default(),
            store,
            Box::new(engine),
            deadbolt,
        );
        app_state.set_config_path(Some(cfg_path.clone()));
        app_state.set_updater(mock_updater.clone());

        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app_state)
            .headless_runtime((1280.0, 800.0), Env::new(true, 2.0));
        rt.frame(1.0 / 60.0);
        assert!(rt.overflow_warnings().is_empty());

        // Trigger :update check and wait for UpdateState::Available.
        rt.update(|app, _tx| {
            app.submit_omnibar(":update");
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches!(rt.state.update_state, UpdateState::Available(_))
            && Instant::now() < deadline
        {
            rt.update(|app, _tx| {
                app.drain_update_events();
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(rt.state.update_state, UpdateState::Available(_)));
        assert_eq!(mock_updater.check_count(), 1);

        // Top-rail update pill renders with 0 overflow at wide and narrow sizes.
        rt.frame(1.0 / 60.0);
        assert!(
            rt.overflow_warnings().is_empty(),
            "wide rail overflow: {:?}",
            rt.overflow_warnings()
        );
        rt.set_viewport((720.0, 520.0), 2.0);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.overflow_warnings().is_empty(),
            "narrow rail overflow: {:?}",
            rt.overflow_warnings()
        );

        // Open Settings -> General by clicking the top-rail pill.
        rt.set_viewport((1280.0, 800.0), 2.0);
        rt.frame(1.0 / 60.0);
        rt.click("update-pill");
        rt.frame(1.0 / 60.0);
        assert!(rt.state.settings.open);
        assert_eq!(rt.state.settings.tab, SettingsTab::General);
        assert!(
            rt.overflow_warnings().is_empty(),
            "wide settings overflow: {:?}",
            rt.overflow_warnings()
        );
        rt.set_viewport((720.0, 520.0), 2.0);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.overflow_warnings().is_empty(),
            "narrow settings overflow: {:?}",
            rt.overflow_warnings()
        );

        // Toggle auto_check_updates and verify persistence (at wide viewport so card is visible).
        rt.set_viewport((1280.0, 800.0), 2.0);
        rt.frame(1.0 / 60.0);
        rt.click("settings-auto-check-updates");
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.config.auto_check_updates);
        let reloaded_cfg = Config::load_or_default(&cfg_path);
        assert!(!reloaded_cfg.auto_check_updates);

        // Install update and verify engine shutdown + swap launch.
        rt.update(|app, _tx| {
            app.install_available_update();
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while !mock_updater.swap_launched() && Instant::now() < deadline {
            rt.update(|app, _tx| {
                app.drain_update_events();
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(mock_updater.swap_launched());
        assert!(matches!(
            rt.state.update_state,
            UpdateState::Installing { .. }
        ));
        assert!(
            sent_log
                .lock()
                .unwrap()
                .iter()
                .any(|m| matches!(m, HostMsg::Shutdown))
        );
    }

    #[test]
    fn headless_space_overview_grid_hints_navigation_and_mutual_exclusion() {
        let rt_tokio = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        );
        let tmp = TempDir::new().unwrap();
        let store = Store::open(&tmp.path().join("overview.db")).unwrap();
        let engine = MockEngineHost::new();
        let deadbolt: Arc<dyn DeadboltBackend> =
            Arc::new(MockDeadboltBackend::new(VaultStatus::Locked {
                touch_id_ready: true,
            }));
        let app_state = SlatApp::with_backends(
            rt_tokio,
            Config::default(),
            store,
            Box::new(engine),
            deadbolt,
        );
        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app_state)
            .headless_runtime((1280.0, 800.0), Env::new(true, 2.0));
        rt.frame(1.0 / 60.0);

        let cmd = Mods {
            cmd: true,
            ..Mods::NONE
        };
        let cmd_shift = Mods {
            cmd: true,
            shift: true,
            ..Mods::NONE
        };

        // Create a second Space so we can test Cmd+2 switching while in Overview.
        rt.update(|app, _tx| {
            app.submit_omnibar(":space new Second");
            app.open_slat("https://second-a.example.com");
            app.open_slat("https://second-b.example.com");
        });
        rt.key(KeyEvent {
            key: Key::Command('1'),
            mods: cmd,
        });
        rt.frame(1.0 / 60.0);

        // 1. Open/close with `z`, `Esc`, and `Cmd+Shift+O` (including from WebInput & PassThrough).
        rt.key(KeyEvent {
            key: Key::Text("z".to_string()),
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.overview.open);
        assert_eq!(rt.state.input_mode, InputMode::Overview);
        assert!(
            rt.overflow_warnings().is_empty(),
            "overview 1 slat overflow: {:?}",
            rt.overflow_warnings()
        );

        // Close via Esc.
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.overview.open);
        assert_eq!(rt.state.input_mode, InputMode::Normal);

        // Open from PassThrough via Cmd+Shift+O.
        rt.key(KeyEvent {
            key: Key::Text("i".to_string()),
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.input_mode, InputMode::PassThrough);
        rt.key(KeyEvent {
            key: Key::Command('o'),
            mods: cmd_shift,
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.overview.open);
        assert_eq!(rt.state.input_mode, InputMode::Overview);

        // Close via Cmd+Shift+O.
        rt.key(KeyEvent {
            key: Key::Command('o'),
            mods: cmd_shift,
        });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.overview.open);

        // Open from WebInput via Cmd+Shift+O.
        rt.update(|app, _tx| {
            let sid = app.workspace.active_space().focused_slat.unwrap();
            app.workspace.slat_mut(sid).unwrap().input_focused = true;
            app.input_mode = InputMode::WebInput;
        });
        rt.key(KeyEvent {
            key: Key::Command('o'),
            mods: cmd_shift,
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.overview.open);
        assert_eq!(rt.state.input_mode, InputMode::Overview);
        rt.update(|app, _tx| {
            let sid = app.workspace.active_space().focused_slat.unwrap();
            app.workspace.slat_mut(sid).unwrap().input_focused = false;
        });

        // 2. Backdrop click dismisses Overview without changing focus.
        let before_focus = rt.state.workspace.active_space().focused_slat;
        rt.click("overview-backdrop");
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.overview.open);
        assert_eq!(rt.state.workspace.active_space().focused_slat, before_focus);

        // 3. Zero overflow across 4, 6, and 18 Slats + bare non-hint letters strictly ignored.
        for target_count in [4usize, 6, 18] {
            rt.update(|app, _tx| {
                while app.workspace.active_space().slats.len() < target_count {
                    let n = app.workspace.active_space().slats.len() + 1;
                    app.open_slat(&format!("https://overview-{n}.example.com"));
                }
                app.open_overview();
            });
            rt.frame(1.0 / 60.0);
            assert!(
                rt.overflow_warnings().is_empty(),
                "overview {target_count} slats overflow: {:?}",
                rt.overflow_warnings()
            );
            rt.update(|app, _tx| app.close_overview());
        }

        // Open Overview with 18 Slats (produces 2-char hints for later Slats) in Strip mode.
        rt.update(|app, _tx| {
            assert_eq!(app.workspace.active_space().layout_mode, LayoutMode::Strip);
            app.open_overview();
        });
        rt.frame(1.0 / 60.0);

        // Bare non-hint letters ('x', 'z', 't', 'o') must NOT close Slats, exit Overview, toggle layout, or open Omnibar.
        let count_before = rt.state.workspace.active_space().slats.len();
        for ch in ["x", "z", "t", "o"] {
            rt.key(KeyEvent {
                key: Key::Text(ch.to_string()),
                mods: Mods::NONE,
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.overview.open);
            assert_eq!(rt.state.workspace.active_space().slats.len(), count_before);
            assert_eq!(
                rt.state.workspace.active_space().layout_mode,
                LayoutMode::Strip
            );
            assert!(!rt.state.omnibar.open);
        }

        // 4. Multi-char hint prefix + Backspace + exact match jumps & reframes Strip.
        let (target_id, target_label) = {
            let sess = rt.state.overview.session.as_ref().unwrap();
            let entry = sess.entries.iter().find(|e| e.label.len() >= 2).unwrap();
            (entry.slat_id, entry.label.clone())
        };
        let mut chars = target_label.chars();
        let first_ch = chars.next().unwrap();
        rt.key(KeyEvent {
            key: Key::Text(first_ch.to_string()),
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.overview.open);
        assert_eq!(
            rt.state.overview.session.as_ref().unwrap().typed,
            first_ch.to_string()
        );
        rt.key(KeyEvent {
            key: Key::Backspace,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.overview.session.as_ref().unwrap().typed.is_empty());

        for ch in target_label.chars() {
            rt.key(KeyEvent {
                key: Key::Text(ch.to_string()),
                mods: Mods::NONE,
            });
        }
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.overview.open);
        assert_eq!(rt.state.input_mode, InputMode::Normal);
        assert_eq!(
            rt.state.workspace.active_space().focused_slat,
            Some(target_id)
        );
        assert_eq!(
            rt.state.workspace.active_space().layout_mode,
            LayoutMode::Strip
        );

        // 5. Arrow keys + Enter jump in Tile mode without mutating layout_mode.
        rt.update(|app, _tx| {
            app.workspace.active_space_mut().layout_mode = LayoutMode::Tile;
            app.open_overview();
            app.overview.selected_index = 0;
        });
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::NONE,
        });
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        let expected_tile_id =
            rt.state.workspace.active_space().slats[rt.state.overview.selected_index].id;
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.overview.open);
        assert_eq!(
            rt.state.workspace.active_space().focused_slat,
            Some(expected_tile_id)
        );
        assert_eq!(
            rt.state.workspace.active_space().layout_mode,
            LayoutMode::Tile
        );

        // 6. Close a Slat inside Overview -> stays open and regenerates hints.
        rt.update(|app, _tx| app.open_overview());
        rt.frame(1.0 / 60.0);
        let victim = rt.state.workspace.active_space().slats[0].id;
        let len_before = rt.state.workspace.active_space().slats.len();
        rt.click(&format!("overview-close-{}", victim.0));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.overview.open);
        assert_eq!(
            rt.state.workspace.active_space().slats.len(),
            len_before - 1
        );
        assert_eq!(
            rt.state.overview.session.as_ref().unwrap().entries.len(),
            len_before - 1
        );

        // 7. Switching Space via Cmd+2 while in Overview keeps Overview open and refreshes hints.
        rt.key(KeyEvent {
            key: Key::Command('2'),
            mods: cmd,
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.overview.open);
        assert_eq!(rt.state.input_mode, InputMode::Overview);
        assert_eq!(rt.state.workspace.active_space().name, "Second");
        assert_eq!(
            rt.state.overview.session.as_ref().unwrap().entries.len(),
            rt.state.workspace.active_space().slats.len()
        );

        // 8. Mutual exclusion with Omnibar / Settings / Help and `:overview` command.
        rt.update(|app, _tx| app.open_help());
        assert!(rt.state.help_open && !rt.state.overview.open);
        rt.update(|app, _tx| app.open_overview());
        assert!(rt.state.overview.open && !rt.state.help_open);
        rt.update(|app, _tx| app.open_settings());
        assert!(rt.state.settings.open && !rt.state.overview.open);
        rt.update(|app, _tx| app.submit_omnibar(":overview"));
        assert!(rt.state.overview.open && !rt.state.settings.open);
    }

    #[test]
    fn headless_theme_presets_and_rail_positions_zero_overflow() {
        let tmp = TempDir::new().unwrap();
        let db_path = tmp.path().join("slat-themes.db");
        let cfg_path = tmp.path().join("config.toml");

        for size in [(1280.0, 800.0), (760.0, 560.0)] {
            let mut app = make_test_app(&db_path);
            app.set_config_path(Some(cfg_path.clone()));
            app.submit_omnibar(":space new Research");
            app.open_slat("https://linear.app/slat/roadmap");
            app.open_slat("https://docs.rs/rune");
            app.open_slat("https://stripe.com/docs");
            app.open_slat("https://developer.mozilla.org/en-US/docs/Web/CSS/Grid");

            let mut rt = App::new(app_spec(|| unreachable!()))
                .with_state(app)
                .headless_runtime(size, Env::new(true, 2.0));
            rt.frame(1.0 / 60.0);

            // Command-driven preset and rail switching.
            for (cmd, expected_preset) in [
                (":theme neo-tokyo", ThemePreset::NeoTokyo),
                (":theme macos", ThemePreset::MacOsGlass),
                (":theme studio", ThemePreset::PaperStudio),
                (":theme aurora", ThemePreset::SpatialAurora),
                (":theme classic", ThemePreset::Classic),
            ] {
                rt.update(|app, _tx| app.submit_omnibar(cmd));
                rt.frame(1.0 / 60.0);
                assert_eq!(rt.state.config.theme_preset, expected_preset);
                assert!(
                    rt.overflow_warnings().is_empty(),
                    "overflow after {cmd} at {size:?}: {:?}",
                    rt.overflow_warnings()
                );
            }

            rt.update(|app, _tx| app.submit_omnibar(":rail left"));
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.config.rail_position, RailPosition::Left);
            assert!(!rt.state.config.sidebar_collapsed);
            assert!(
                rt.overflow_warnings().is_empty(),
                "overflow after :rail left at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            // Toggle sidebar via Cmd+Shift+S.
            rt.key(KeyEvent {
                key: Key::Command('s'),
                mods: Mods {
                    cmd: true,
                    shift: true,
                    ..Mods::NONE
                },
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.config.sidebar_collapsed);
            assert!(
                rt.overflow_warnings().is_empty(),
                "overflow with collapsed sidebar at {size:?}: {:?}",
                rt.overflow_warnings()
            );

            rt.update(|app, _tx| app.submit_omnibar(":sidebar"));
            rt.frame(1.0 / 60.0);
            assert!(!rt.state.config.sidebar_collapsed);

            // Matrix: all 5 presets x Top/Left x Strip/Tile/Overview/Hint/Omnibar/Settings(Large).
            for preset in ThemePreset::ALL {
                for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
                    rt.update(|app, tx| {
                        app.set_theme_preset(preset, Some(tx));
                        app.set_theme_mode(mode);
                    });
                    rt.frame(1.0 / 60.0);
                    assert!(
                        rt.overflow_warnings().is_empty(),
                        "overflow for {preset:?}/{mode:?} at {size:?}: {:?}",
                        rt.overflow_warnings()
                    );
                }

                for rail in RailPosition::ALL {
                    rt.update(|app, _tx| {
                        app.set_theme_mode(ThemeMode::System);
                        app.set_rail_position(rail);
                    });
                    rt.frame(1.0 / 60.0);
                    assert!(
                        rt.overflow_warnings().is_empty(),
                        "overflow for {preset:?} strip rail {rail:?} at {size:?}: {:?}",
                        rt.overflow_warnings()
                    );

                    // Tile mode with 5 slats (triggers pagination pill alongside bottom dock).
                    rt.update(|app, _tx| {
                        app.workspace.active_space_mut().layout_mode = LayoutMode::Tile;
                    });
                    rt.frame(1.0 / 60.0);
                    assert!(
                        rt.overflow_warnings().is_empty(),
                        "overflow for {preset:?} tile rail {rail:?} at {size:?}: {:?}",
                        rt.overflow_warnings()
                    );

                    // Hint mode badges.
                    rt.update(|app, _tx| {
                        app.dispatch_action(Action::EnterHintMode { new_slat: false });
                    });
                    rt.frame(1.0 / 60.0);
                    assert!(
                        rt.overflow_warnings().is_empty(),
                        "overflow for {preset:?} hints rail {rail:?} at {size:?}: {:?}",
                        rt.overflow_warnings()
                    );
                    rt.update(|app, _tx| {
                        app.dispatch_action(Action::ExitToNormal);
                    });

                    // Overview mode.
                    rt.update(|app, _tx| app.open_overview());
                    rt.frame(1.0 / 60.0);
                    assert!(
                        rt.overflow_warnings().is_empty(),
                        "overflow for {preset:?} overview rail {rail:?} at {size:?}: {:?}",
                        rt.overflow_warnings()
                    );
                    rt.update(|app, _tx| app.close_overview());

                    // Omnibar open.
                    rt.update(|app, _tx| app.open_omnibar(OmnibarMode::SpaceSwitcher, ":"));
                    rt.frame(1.0 / 60.0);
                    assert!(
                        rt.overflow_warnings().is_empty(),
                        "overflow for {preset:?} omnibar rail {rail:?} at {size:?}: {:?}",
                        rt.overflow_warnings()
                    );
                    rt.update(|app, _tx| {
                        app.omnibar.open = false;
                        app.input_mode = InputMode::Normal;
                    });

                    // Settings -> Appearance with Large font size.
                    rt.update(|app, _tx| {
                        app.set_font_size(UiFontSize::Large);
                        app.open_settings_tab(SettingsTab::Appearance);
                    });
                    rt.frame(1.0 / 60.0);
                    assert!(
                        rt.overflow_warnings().is_empty(),
                        "overflow for {preset:?} settings(Large) rail {rail:?} at {size:?}: {:?}",
                        rt.overflow_warnings()
                    );
                    rt.update(|app, _tx| {
                        app.settings.open = false;
                        app.set_font_size(UiFontSize::Regular);
                        app.input_mode = InputMode::Normal;
                        app.workspace.active_space_mut().layout_mode = LayoutMode::Strip;
                    });
                }
            }

            // Persist SpatialAurora + Left collapsed and verify config reload.
            rt.update(|app, tx| {
                app.set_theme_preset(ThemePreset::SpatialAurora, Some(tx));
                app.toggle_sidebar_collapsed();
            });
            let loaded = Config::load_or_default(&cfg_path);
            assert_eq!(loaded.theme_preset, ThemePreset::SpatialAurora);
            assert_eq!(loaded.rail_position, RailPosition::Left);
            assert!(loaded.sidebar_collapsed);
        }
    }

    #[test]
    fn drain_engine_events_skips_ui_rebuild_for_frame_ack_and_cursor() {
        let rt_tokio = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap(),
        );
        let store = Store::open_in_memory().unwrap();
        let engine = MockEngineHost::new();
        let incoming = engine.incoming_handle();
        let deadbolt: Arc<dyn DeadboltBackend> =
            Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
        let mut app = SlatApp::with_backends(
            rt_tokio,
            Config::default(),
            store,
            Box::new(engine),
            deadbolt,
        );
        // Drain initial CreateSlat metadata events.
        let _ = app.drain_engine_events();
        let sid = app.workspace.active_space().focused_slat.unwrap();

        {
            let mut q = incoming.lock().unwrap();
            q.push_back(EngineMsg::Ready { version: 2 });
            q.push_back(EngineMsg::FrameAck {
                slat_id: sid,
                frame_id: 42,
            });
            q.push_back(EngineMsg::SlatCursor {
                slat_id: sid,
                cursor: slat_ipc::CursorKind::Hand,
            });
        }
        assert!(
            !app.drain_engine_events(),
            "no-op engine messages must not trigger UI rebuilds"
        );

        incoming
            .lock()
            .unwrap()
            .push_back(EngineMsg::SlatBlockedCount {
                slat_id: sid,
                total_blocked: 7,
            });
        assert!(
            app.drain_engine_events(),
            "state-mutating engine messages must trigger UI rebuilds"
        );
        assert_eq!(app.workspace.slat(sid).unwrap().1.blocked_count, 7);
    }

    #[test]
    fn headless_top_rail_settings_icon_button_layout_a11y_and_click() {
        let tmp = TempDir::new().unwrap();
        let db_path = tmp.path().join("slat-settings-icon.db");
        let app = make_test_app(&db_path);

        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app)
            .headless_runtime((1280.0, 800.0), Env::new(true, 2.0));
        rt.frame(1.0 / 60.0);

        let assert_settings_icon_btn = |elements: &[rune::ElementInfo], expected_size: [f32; 2]| {
            let btn = elements
                .iter()
                .find(|el| el.key.as_deref() == Some("settings-pill"))
                .expect("settings-pill button must exist");
            assert_eq!(btn.role, "button");
            assert_eq!(btn.rect[2], expected_size[0]);
            assert_eq!(btn.rect[3], expected_size[1]);
            assert!(
                btn.accessible_name
                    .as_deref()
                    .is_some_and(|n| n.starts_with("Settings")),
                "expected accessible_name starting with Settings, got {:?}",
                btn.accessible_name
            );
            let [bx, by, bw, bh] = btn.rect;
            let has_icon = elements.iter().any(|el| {
                el.role == "icon"
                    && (el.path.starts_with(&btn.path)
                        || (el.rect[0] >= bx
                            && el.rect[1] >= by
                            && el.rect[0] + el.rect[2] <= bx + bw
                            && el.rect[1] + el.rect[3] <= by + bh))
            });
            assert!(has_icon, "settings-pill must contain an icon element");
        };

        assert!(
            rt.overflow_warnings().is_empty(),
            "top rail overflow warnings: {:?}",
            rt.overflow_warnings()
        );
        assert_settings_icon_btn(&rt.elements(), [24.0, 24.0]);

        rt.click("settings-pill");
        assert!(rt.state.settings.open);
        assert_eq!(rt.state.input_mode, InputMode::Settings);
        rt.click("settings-pill");
        assert!(!rt.state.settings.open);
        assert_eq!(rt.state.input_mode, InputMode::Normal);

        rt.update(|app, _tx| {
            app.set_rail_position(RailPosition::Left);
            app.config.sidebar_collapsed = true;
        });
        rt.frame(1.0 / 60.0);

        assert!(
            rt.overflow_warnings().is_empty(),
            "collapsed left sidebar overflow warnings: {:?}",
            rt.overflow_warnings()
        );
        assert_settings_icon_btn(&rt.elements(), [30.0, 26.0]);

        rt.click("settings-pill");
        assert!(rt.state.settings.open);
        assert_eq!(rt.state.input_mode, InputMode::Settings);
    }
}
