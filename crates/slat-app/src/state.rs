//! Top-level `SlatApp` state, action dispatch, persistence, and Rune `AppSpec`.

use crate::engine_host::{EngineBackend, RealEngineHost, key_event_to_host_msg, rune_mods_to_ipc};
use crate::theme::{ThemePalette, color_scheme_of};
use crate::views;
use rune::{AppHandle, AppSpec, Cx, El, Key, KeyEvent, TextEdit, Tx, Waker, col, el};
use slat_core::store::Store;
use slat_core::{
    Action, Config, HistoryHit, InputMode, KeyRouter, KeyStroke, LayoutMode, Modifiers,
    ResolvedInput, RouteOutcome, SlatId, SlatRect, SpaceId, ThemeMode, WorkspaceState,
    compute_strip_layout, compute_tile_layout, ensure_focused_visible, resolve_omnibar_input,
};
use slat_deadbolt::{DeadboltBackend, LiveDeadboltBackend, VaultStatus};
use slat_ipc::{EngineMsg, HostMsg};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::runtime::{Builder, Runtime};

/// Top HUD Space rail height in logical points.
pub const SPACE_RAIL_HEIGHT: f32 = 32.0;
/// Per-Slat header bar height in logical points.
pub const SLAT_HEADER_HEIGHT: f32 = 28.0;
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
    pub history_hits: Vec<HistoryHit>,
    pub selected: usize,
}

impl Default for OmnibarState {
    fn default() -> Self {
        Self {
            open: false,
            mode: OmnibarMode::NavigateCurrent,
            query: TextEdit::new(""),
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

/// Core Slat desktop application state driven by `rune::AppSpec`.
pub struct SlatApp {
    pub rt: Arc<Runtime>,
    pub workspace: WorkspaceState,
    pub config: Config,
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
    pub deadbolt_msg_tx: mpsc::Sender<VaultStatus>,
    pub deadbolt_msg_rx: mpsc::Receiver<VaultStatus>,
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
        let (deadbolt_msg_tx, deadbolt_msg_rx) = mpsc::channel();

        let mut app = Self {
            rt,
            workspace,
            config,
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
        let config = Config::default_path()
            .map(|p| Config::load_or_default(&p))
            .unwrap_or_default();
        let store = match Store::default_db_path() {
            Some(p) => Store::open(&p).map_err(|e| format!("store open: {e}"))?,
            None => Store::open_in_memory().map_err(|e| format!("store open: {e}"))?,
        };
        let engine = Box::new(RealEngineHost::start(Arc::clone(&rt))?);
        let deadbolt: Arc<dyn DeadboltBackend> = {
            let _guard = rt.enter();
            Arc::new(LiveDeadboltBackend::spawn_default())
        };
        Ok(Self::with_backends(rt, config, store, engine, deadbolt))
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
    }

    fn create_slat_in_engine(&mut self, slat_id: SlatId, url: &str, vw: f32, vh: f32, scale: f32) {
        if self.created_slats.contains_key(&slat_id) {
            return;
        }
        self.created_slats.insert(slat_id, true);
        let surface = self.engine.surface_for(slat_id);
        self.surfaces.insert(slat_id, surface);
        self.engine.send(HostMsg::CreateSlat {
            slat_id,
            url: url.to_string(),
            width_pt: vw.max(1.0),
            height_pt: (vh - SLAT_HEADER_HEIGHT).max(1.0),
            scale,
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
            let _ = self.store.save_workspace(&self.workspace);
            self.dirty = false;
            self.dirty_since = None;
        }
    }

    pub fn active_layout_rects(&self, vw: f32, vh: f32) -> (Vec<SlatRect>, Option<String>) {
        let space = self.workspace.active_space();
        match space.layout_mode {
            LayoutMode::Strip => {
                let layout = compute_strip_layout(space, vw, vh, WORKSPACE_GAP);
                (layout.rects, None)
            }
            LayoutMode::Tile => {
                let layout = compute_tile_layout(space, vw, vh, WORKSPACE_GAP);
                (layout.rects, layout.pagination.pill_text())
            }
        }
    }

    /// Syncs `HostMsg::SetVisibility` for active space Slats and hides Slats in inactive spaces.
    pub fn sync_visibility(&mut self, vw: f32, vh: f32, scale: f32) {
        self.last_viewport = (vw, vh, scale);
        let active_space_id = self.workspace.active_space;
        let (rects, _) = self.active_layout_rects(vw, vh);

        let mut desired: HashMap<SlatId, (bool, f32, f32)> = HashMap::new();
        for rect in rects {
            let awake = rect.visible || rect.preload;
            let content_h = (rect.height - SLAT_HEADER_HEIGHT).max(1.0);
            desired.insert(rect.slat_id, (awake, rect.width.max(1.0), content_h));
        }

        for space in &self.workspace.spaces {
            if space.id == active_space_id {
                continue;
            }
            for slat in &space.slats {
                desired.entry(slat.id).or_insert((
                    false,
                    vw.max(1.0),
                    (vh - SLAT_HEADER_HEIGHT).max(1.0),
                ));
            }
        }

        for (slat_id, (visible, w_pt, h_pt)) in desired {
            let key = (
                visible,
                w_pt.round().max(1.0) as u32,
                h_pt.round().max(1.0) as u32,
            );
            if self.visibility_cache.get(&slat_id) != Some(&key) {
                self.visibility_cache.insert(slat_id, key);
                self.engine.send(HostMsg::SetVisibility {
                    slat_id,
                    visible,
                    width_pt: w_pt,
                    height_pt: h_pt,
                    scale,
                });
            }
        }
    }

    pub fn reframe_strip_to_focused(&mut self) {
        let (vw, _, _) = self.last_viewport;
        let space = self.workspace.active_space();
        if space.layout_mode == LayoutMode::Strip {
            self.target_strip_scroll_x = ensure_focused_visible(space, vw, WORKSPACE_GAP);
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

    pub fn pan_strip_horizontal(&mut self, dx: f32) {
        let (vw, vh, _) = self.last_viewport;
        let space = self.workspace.active_space_mut();
        if space.layout_mode != LayoutMode::Strip {
            return;
        }
        let layout = compute_strip_layout(space, vw, vh, WORKSPACE_GAP);
        let next = (space.strip_scroll_x - dx).clamp(0.0, layout.max_scroll_x);
        space.strip_scroll_x = next;
        self.target_strip_scroll_x = next;
        self.mark_dirty();
    }

    pub fn open_omnibar(&mut self, mode: OmnibarMode, prefill: &str) {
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
        if self.workspace.close_slat(slat_id).is_some() {
            self.engine.send(HostMsg::CloseSlat { slat_id });
            self.engine.unregister_surface(slat_id);
            self.surfaces.remove(&slat_id);
            self.created_slats.remove(&slat_id);
            self.visibility_cache.remove(&slat_id);
            let (vw, vh, scale) = self.last_viewport;
            self.reframe_strip_to_focused();
            self.sync_visibility(vw, vh, scale);
            self.mark_dirty();
        }
    }

    pub fn focus_slat(&mut self, slat_id: SlatId) {
        let space = self.workspace.active_space_mut();
        if space.slats.iter().any(|s| s.id == slat_id) {
            space.focused_slat = Some(slat_id);
            self.engine.send(HostMsg::FocusSlat {
                slat_id,
                focused: true,
            });
            let (vw, vh, scale) = self.last_viewport;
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
                        self.workspace.create_space(label);
                        self.open_slat(&self.config.default_new_slat_url.clone());
                    }
                    "rename" => {
                        let active = self.workspace.active_space;
                        if self.workspace.rename_space(active, rest) {
                            self.mark_dirty();
                        }
                    }
                    _ => {}
                }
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
            "shield" => self.toggle_shield_for_focused(),
            "update-filters" => {
                self.engine.send(HostMsg::ReloadFilters);
                self.status_notice = Some("Reloaded local filter lists".to_string());
            }
            "theme" => {
                let next = match args.to_ascii_lowercase().as_str() {
                    "light" => Some(ThemeMode::Light),
                    "dark" => Some(ThemeMode::Dark),
                    "system" => Some(ThemeMode::System),
                    _ => None,
                };
                if let Some(mode) = next {
                    self.config.theme = mode;
                    if let Some(ref handle) = self.app_handle {
                        handle.set_color_scheme(color_scheme_of(mode));
                    }
                    self.status_notice = Some(format!("Theme: {mode:?}"));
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
            self.mark_dirty();
        }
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
            Action::SwitchSpace(one_based) => {
                if self.workspace.switch_space_index(one_based).is_some() {
                    self.target_strip_scroll_x = self.workspace.active_space().strip_scroll_x;
                    self.reframe_strip_to_focused();
                    self.sync_visibility(vw, vh, scale);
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
            Action::EnterHintMode { .. } => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.input_mode = InputMode::Hint;
                    self.engine.send(HostMsg::ScanHints { slat_id });
                }
            }
            Action::EnterPassThrough => {
                self.input_mode = InputMode::PassThrough;
            }
            Action::ExitToNormal => {
                self.omnibar.open = false;
                self.find_bar.open = false;
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    self.engine.send(HostMsg::StopFind { slat_id });
                }
                self.input_mode = InputMode::Normal;
            }
            Action::BlurPageInput => {
                if let Some(slat_id) = self.workspace.active_space().focused_slat {
                    if let Some(slat) = self.workspace.slat_mut(slat_id) {
                        slat.input_focused = false;
                    }
                    self.engine.send(HostMsg::BlurActiveInput { slat_id });
                }
                self.input_mode = InputMode::Normal;
            }
            Action::OpenFind => {
                self.find_bar.open = true;
                self.input_mode = InputMode::Find;
            }
            Action::OpenDeadboltPicker => {
                self.input_mode = InputMode::DeadboltPicker;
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
        for ev in events {
            match ev {
                EngineMsg::Ready { .. } => {}
                EngineMsg::SlatMeta {
                    slat_id,
                    url,
                    title,
                    is_loading,
                    can_go_back,
                    can_go_forward,
                } => {
                    if let Some(slat) = self.workspace.slat_mut(slat_id) {
                        if !url.is_empty() {
                            slat.url = url.clone();
                        }
                        if !title.is_empty() {
                            slat.title = title.clone();
                        }
                        slat.is_loading = is_loading;
                        slat.can_go_back = can_go_back;
                        slat.can_go_forward = can_go_forward;
                    }
                    if !is_loading && !url.is_empty() {
                        let _ = self.store.record_visit(&url, &title, now);
                        self.mark_dirty();
                    }
                }
                EngineMsg::SlatOpenRequested { url, .. } => {
                    self.open_slat(&url);
                }
                EngineMsg::SlatInputFocus { slat_id, focused } => {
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
                    if let Some(slat) = self.workspace.slat_mut(slat_id) {
                        slat.blocked_count = total_blocked.min(u32::MAX as u64) as u32;
                    }
                }
                EngineMsg::FindResult {
                    slat_id: _,
                    count,
                    active_ordinal,
                } => {
                    self.find_bar.count = count;
                    self.find_bar.active_ordinal = active_ordinal;
                }
                EngineMsg::DownloadStarted {
                    download_id,
                    url,
                    filename,
                    total_bytes,
                } => {
                    self.downloads.push(DownloadToast {
                        download_id,
                        filename,
                        url,
                        received_bytes: 0,
                        total_bytes,
                        done: false,
                        success: false,
                        path: None,
                        error: None,
                    });
                }
                EngineMsg::DownloadProgress {
                    download_id,
                    received_bytes,
                    total_bytes,
                } => {
                    if let Some(item) = self
                        .downloads
                        .iter_mut()
                        .find(|d| d.download_id == download_id)
                    {
                        item.received_bytes = received_bytes;
                        item.total_bytes = total_bytes;
                    }
                }
                EngineMsg::DownloadDone {
                    download_id,
                    path,
                    success,
                    error,
                } => {
                    if let Some(item) = self
                        .downloads
                        .iter_mut()
                        .find(|d| d.download_id == download_id)
                    {
                        item.done = true;
                        item.success = success;
                        item.path = Some(path);
                        item.error = error;
                    }
                }
                EngineMsg::SlatCrashed { slat_id } => {
                    if let Some(slat) = self.workspace.slat_mut(slat_id) {
                        slat.crashed = true;
                        slat.is_loading = false;
                    }
                }
                EngineMsg::SlatCursor { .. }
                | EngineMsg::HintsScanned { .. }
                | EngineMsg::LoginFormDetected { .. }
                | EngineMsg::LoginSubmitted { .. }
                | EngineMsg::FrameAck { .. } => {}
            }
        }
        true
    }

    pub fn handle_global_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let stroke = rune_key_to_stroke(ev);
        let page_focused = self
            .workspace
            .active_space()
            .focused()
            .is_some_and(|s| s.input_focused);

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
        let w = waker;
        app.rt.spawn(async move {
            while rx.changed().await.is_ok() {
                let status = *rx.borrow();
                if tx.send(status).is_err() {
                    break;
                }
                w();
            }
        });
    }
}

fn poll(app: &mut SlatApp, _now_s: f64, _tx: &mut Tx) -> bool {
    let mut changed = app.drain_engine_events();
    while let Ok(status) = app.deadbolt_msg_rx.try_recv() {
        app.vault_status = status;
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
    let palette = ThemePalette::for_mode(state.config.theme, cx.system_dark());
    cx.foreground(palette.fg);

    let (win_w, win_h) = cx.window_size();
    let workspace_w = win_w.max(1.0);
    let workspace_h = (win_h - SPACE_RAIL_HEIGHT).max(1.0);

    let layout = col()
        .key("slat-shell")
        .w_full()
        .h_full()
        .fill(palette.bg)
        .child(views::space_rail::view(state, &palette))
        .child(views::workspace::view(
            state,
            &palette,
            workspace_w,
            workspace_h,
        ));

    let mut root = el()
        .key("slat-root")
        .w_full()
        .h_full()
        .clip_soft(0.0)
        .child(layout);

    if state.omnibar.open {
        root = root.child(views::omnibar::view(state, &palette));
    }
    if state.find_bar.open {
        root = root.child(views::find_bar::view(state, &palette));
    }
    if !state.downloads.is_empty() {
        root = root.child(views::downloads_toast::view(state, &palette));
    }

    root
}

/// Builds the Rune [`AppSpec`] for `SlatApp`.
pub fn app_spec(init: fn() -> SlatApp) -> AppSpec<SlatApp> {
    AppSpec {
        min_size: Some((720.0, 480.0)),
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
}
