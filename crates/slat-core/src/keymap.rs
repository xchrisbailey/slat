use crate::config::KeymapOverrides;
use serde::{Deserialize, Serialize};

/// Current keyboard routing mode for `slat-app`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    #[default]
    Normal,
    WebInput,
    PassThrough,
    Hint,
    Overview,
    Omnibar,
    Find,
    DeadboltPicker,
    PasskeyPrompt,
    Help,
    Settings,
    SpaceManager,
    ContextMenu,
    Downloads,
    Library,
}

impl InputMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::WebInput => "WEB INPUT",
            Self::PassThrough => "PASS-THROUGH",
            Self::Hint => "HINT",
            Self::Overview => "OVERVIEW",
            Self::Omnibar => "OMNIBAR",
            Self::Find => "FIND",
            Self::DeadboltPicker => "DEADBOLT",
            Self::PasskeyPrompt => "PASSKEY",
            Self::Help => "HELP",
            Self::Settings => "SETTINGS",
            Self::SpaceManager => "SPACES",
            Self::ContextMenu => "MENU",
            Self::Downloads => "DOWNLOADS",
            Self::Library => "LIBRARY",
        }
    }

    pub fn friendly_label(self) -> &'static str {
        match self {
            Self::Normal => "Browse",
            Self::WebInput => "Typing",
            Self::PassThrough => "Pass-through",
            Self::Hint => "Link Hints",
            Self::Overview => "Overview",
            Self::Omnibar => "Search",
            Self::Find => "Find",
            Self::DeadboltPicker => "Vault",
            Self::PasskeyPrompt => "Passkey",
            Self::Help => "Shortcuts",
            Self::Settings => "Settings",
            Self::SpaceManager => "Spaces",
            Self::ContextMenu => "Menu",
            Self::Downloads => "Downloads",
            Self::Library => "Library",
        }
    }
}

/// Modifier state on a keyboard event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Modifiers {
    pub cmd: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub opt: bool,
}

/// Normalized key stroke routed through [`KeyRouter`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyStroke {
    pub key: String,
    pub modifiers: Modifiers,
}

impl KeyStroke {
    pub fn bare(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            modifiers: Modifiers::default(),
        }
    }

    pub fn cmd(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            modifiers: Modifiers {
                cmd: true,
                ..Modifiers::default()
            },
        }
    }

    pub fn cmd_shift(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            modifiers: Modifiers {
                cmd: true,
                shift: true,
                ..Modifiers::default()
            },
        }
    }
}

/// High-level browser, spatial, and UX actions dispatched by [`KeyRouter`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Action {
    OpenOmnibar,
    OpenOmnibarNewSlat,
    OpenSpaceSwitcher,
    FocusSlatDelta(i32),
    MoveSlatDelta(i32),
    CycleWidthPreset,
    ToggleLayoutMode,
    ToggleOverview,
    SwitchSpace(usize),
    NewSlat,
    CloseSlat,
    ReopenClosedSlat,
    Reload,
    GoBack,
    GoForward,
    ScrollBy { dx: i32, dy: i32 },
    ScrollTop,
    ScrollBottom,
    CopyUrl,
    EnterHintMode { new_slat: bool },
    EnterPassThrough,
    ExitToNormal,
    BlurPageInput,
    OpenFind,
    OpenDeadboltPicker,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleShield,
    ToggleDownloads,
    ToggleDevTools,
    ToggleBookmark,
    OpenBookmarks,
    OpenHistory,
    ToggleHelp,
    ToggleSettings,
    ToggleSidebar,
    Quit,
}

/// Result of routing a [`KeyStroke`] through [`KeyRouter::route`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteOutcome {
    Action(Action),
    PendingChord,
    ForwardToPage,
    Ignore,
}

/// Dual-Layer Vimium + `Cmd` key router that preserves Spaceman WM chords.
#[derive(Debug, Clone, Default)]
pub struct KeyRouter {
    pending_prefix: Option<char>,
    overrides: KeymapOverrides,
}

impl KeyRouter {
    pub fn new(overrides: KeymapOverrides) -> Self {
        Self {
            pending_prefix: None,
            overrides,
        }
    }

    pub fn clear_pending(&mut self) {
        self.pending_prefix = None;
    }

    pub fn set_overrides(&mut self, overrides: KeymapOverrides) {
        self.overrides = overrides;
    }

    /// Routes a keystroke according to Dual-Layer precedence:
    /// 1. `Option` / `Option+Shift` chords (without `Cmd`) are NEVER intercepted (Spaceman WM).
    /// 2. `Cmd` chords ALWAYS belong to `slat` (regardless of `WebInput` / `PassThrough`).
    /// 3. `PassThrough` forwards non-`Cmd` keys except `Esc`.
    /// 4. `WebInput` / `page_input_focused` forwards non-`Cmd` keys except `Esc` (which blurs).
    /// 5. `Normal` dispatches Vimium single-key & 2-key (`gg`, `yy`) commands.
    pub fn route(
        &mut self,
        mode: InputMode,
        page_input_focused: bool,
        stroke: &KeyStroke,
    ) -> RouteOutcome {
        let key = stroke.key.as_str();
        let mods = stroke.modifiers;

        // Spaceman WM compatibility: Option/Option+Shift chords without Cmd are untouched.
        if mods.opt && !mods.cmd {
            self.pending_prefix = None;
            return RouteOutcome::ForwardToPage;
        }

        // Layer 1: Cmd chords always preempt web page focus & pass-through.
        if mods.cmd {
            self.pending_prefix = None;
            if let Some(action) = self.route_cmd(key, mods) {
                return RouteOutcome::Action(action);
            }
            return RouteOutcome::ForwardToPage;
        }

        // Modal overlays (Hint, Omnibar, Find, DeadboltPicker, PasskeyPrompt, Help, Settings, SpaceManager) handle their own non-Cmd input.
        if matches!(
            mode,
            InputMode::Hint
                | InputMode::Overview
                | InputMode::Omnibar
                | InputMode::Find
                | InputMode::DeadboltPicker
                | InputMode::PasskeyPrompt
                | InputMode::Help
                | InputMode::Settings
                | InputMode::SpaceManager
                | InputMode::ContextMenu
                | InputMode::Downloads
                | InputMode::Library
        ) {
            self.pending_prefix = None;
            if key == "Escape" {
                return RouteOutcome::Action(Action::ExitToNormal);
            }
            if mode == InputMode::Help && key == "?" {
                return RouteOutcome::Action(Action::ToggleHelp);
            }
            return RouteOutcome::Ignore;
        }

        // Pass-through mode forwards everything except Esc / Cmd+Esc.
        if mode == InputMode::PassThrough {
            self.pending_prefix = None;
            if key == "Escape" {
                return RouteOutcome::Action(Action::ExitToNormal);
            }
            return RouteOutcome::ForwardToPage;
        }

        // Auto-yield when a page input is focused (WebInput or page_input_focused).
        if mode == InputMode::WebInput || page_input_focused {
            self.pending_prefix = None;
            if key == "Escape" {
                return RouteOutcome::Action(Action::BlurPageInput);
            }
            return RouteOutcome::ForwardToPage;
        }

        // Ctrl-only bindings (e.g. Ctrl+d / Ctrl+u half-page scroll) are optional; bare keys below.
        if mods.ctrl {
            self.pending_prefix = None;
            return match key {
                "d" => RouteOutcome::Action(Action::ScrollBy { dx: 0, dy: 320 }),
                "u" => RouteOutcome::Action(Action::ScrollBy { dx: 0, dy: -320 }),
                _ => RouteOutcome::ForwardToPage,
            };
        }

        // Configurable overrides on bare keys.
        if let Some(action) = self.overrides.lookup_bare(key) {
            self.pending_prefix = None;
            return RouteOutcome::Action(action);
        }

        // Two-key sequences (`gg`, `yy`).
        if let Some(prefix) = self.pending_prefix.take() {
            match (prefix, key) {
                ('g', "g") => return RouteOutcome::Action(Action::ScrollTop),
                ('y', "y") => return RouteOutcome::Action(Action::CopyUrl),
                _ => {}
            }
        }

        match key {
            "g" => {
                self.pending_prefix = Some('g');
                RouteOutcome::PendingChord
            }
            "y" => {
                self.pending_prefix = Some('y');
                RouteOutcome::PendingChord
            }
            _ => {
                let default_bare = match key {
                    "G" => Some(("scroll_bottom", Action::ScrollBottom)),
                    "j" => Some(("scroll_down", Action::ScrollBy { dx: 0, dy: 80 })),
                    "k" => Some(("scroll_up", Action::ScrollBy { dx: 0, dy: -80 })),
                    "h" => Some(("scroll_left", Action::ScrollBy { dx: -80, dy: 0 })),
                    "l" => Some(("scroll_right", Action::ScrollBy { dx: 80, dy: 0 })),
                    "d" => Some(("scroll_half_down", Action::ScrollBy { dx: 0, dy: 320 })),
                    "u" => Some(("scroll_half_up", Action::ScrollBy { dx: 0, dy: -320 })),
                    "H" => Some(("go_back", Action::GoBack)),
                    "L" => Some(("go_forward", Action::GoForward)),
                    "[" => Some(("focus_prev_slat", Action::FocusSlatDelta(-1))),
                    "]" => Some(("focus_next_slat", Action::FocusSlatDelta(1))),
                    "{" => Some(("move_slat_left", Action::MoveSlatDelta(-1))),
                    "}" => Some(("move_slat_right", Action::MoveSlatDelta(1))),
                    "t" => Some(("toggle_layout_mode", Action::ToggleLayoutMode)),
                    "z" => Some(("toggle_overview", Action::ToggleOverview)),
                    "r" => Some(("cycle_width_preset", Action::CycleWidthPreset)),
                    "o" => Some(("open_omnibar", Action::OpenOmnibar)),
                    "O" => Some(("open_omnibar_new_slat", Action::OpenOmnibarNewSlat)),
                    "x" => Some(("close_slat", Action::CloseSlat)),
                    "X" => Some(("reopen_closed_slat", Action::ReopenClosedSlat)),
                    "f" => Some(("enter_hint_mode", Action::EnterHintMode { new_slat: false })),
                    "F" => Some((
                        "enter_hint_mode_new_slat",
                        Action::EnterHintMode { new_slat: true },
                    )),
                    "i" => Some(("enter_pass_through", Action::EnterPassThrough)),
                    "?" => Some(("toggle_help", Action::ToggleHelp)),
                    "Escape" => return RouteOutcome::Action(Action::ExitToNormal),
                    _ => None,
                };
                if let Some((action_id, action)) = default_bare
                    && !self.overrides.is_action_rebound(action_id)
                {
                    RouteOutcome::Action(action)
                } else {
                    RouteOutcome::ForwardToPage
                }
            }
        }
    }

    fn route_cmd(&self, key: &str, mods: Modifiers) -> Option<Action> {
        if let Some(action) = self.overrides.lookup_cmd(key, mods) {
            return Some(action);
        }
        let bytes = key.as_bytes();
        let (action_id, action) = if bytes.len() == 1 {
            match (bytes[0].to_ascii_lowercase(), mods.shift) {
                (b'l', false) => ("open_omnibar_cmd", Action::OpenOmnibar),
                (b'k', false) => ("open_space_switcher", Action::OpenSpaceSwitcher),
                (b't', false) => ("new_slat", Action::NewSlat),
                (b't', true) => ("reopen_closed_slat_cmd", Action::ReopenClosedSlat),
                (b'o', true) => ("toggle_overview_cmd", Action::ToggleOverview),
                (b'w', false) => ("close_slat_cmd", Action::CloseSlat),
                (b'r', false) => ("reload", Action::Reload),
                (b'd', false) => ("toggle_bookmark", Action::ToggleBookmark),
                (b'b', true) => ("open_bookmarks", Action::OpenBookmarks),
                (b'y', false) => ("open_history", Action::OpenHistory),
                (b'f', false) => ("open_find", Action::OpenFind),
                (b'i', true) => ("toggle_devtools", Action::ToggleDevTools),
                (b'j', true) => ("toggle_downloads", Action::ToggleDownloads),
                (b'p', true) => ("open_deadbolt_picker", Action::OpenDeadboltPicker),
                (b's', true) => ("toggle_sidebar", Action::ToggleSidebar),
                (b'?', _) | (b'/', true) => ("toggle_help", Action::ToggleHelp),
                (b',', false) => ("toggle_settings", Action::ToggleSettings),
                (b'[', false) => return Some(Action::FocusSlatDelta(-1)),
                (b']', false) => return Some(Action::FocusSlatDelta(1)),
                (b'{', true) | (b'[', true) => return Some(Action::MoveSlatDelta(-1)),
                (b'}', true) | (b']', true) => return Some(Action::MoveSlatDelta(1)),
                (b'=', _) | (b'+', _) => ("zoom_in", Action::ZoomIn),
                (b'-', false) => ("zoom_out", Action::ZoomOut),
                (b'0', false) => ("zoom_reset", Action::ZoomReset),
                (b'q', false) => return Some(Action::Quit),
                (b'1', false) => return Some(Action::SwitchSpace(1)),
                (b'2', false) => return Some(Action::SwitchSpace(2)),
                (b'3', false) => return Some(Action::SwitchSpace(3)),
                (b'4', false) => return Some(Action::SwitchSpace(4)),
                (b'5', false) => return Some(Action::SwitchSpace(5)),
                (b'6', false) => return Some(Action::SwitchSpace(6)),
                (b'7', false) => return Some(Action::SwitchSpace(7)),
                (b'8', false) => return Some(Action::SwitchSpace(8)),
                (b'9', false) => return Some(Action::SwitchSpace(9)),
                _ => return None,
            }
        } else if key.eq_ignore_ascii_case("escape") {
            return Some(Action::ExitToNormal);
        } else {
            return None;
        };
        if self.overrides.is_action_rebound(action_id) {
            None
        } else {
            Some(action)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tear_pbt::r#gen as pbt_gen;
    use tear_pbt::prelude::*;

    #[test]
    fn key_router_precedence_invariants_pbt() {
        let mode_gen = pbt_gen::one_of([
            pbt_gen::constant(InputMode::Normal),
            pbt_gen::constant(InputMode::WebInput),
            pbt_gen::constant(InputMode::PassThrough),
        ]);
        let key_gen = pbt_gen::one_of([
            pbt_gen::constant("j"),
            pbt_gen::constant("k"),
            pbt_gen::constant("f"),
            pbt_gen::constant("t"),
            pbt_gen::constant("i"),
            pbt_gen::constant("Escape"),
            pbt_gen::constant("a"),
        ]);

        property(
            pbt_gen::tuple((mode_gen, pbt_gen::bool(), key_gen, pbt_gen::bool())),
            |_cx, (mode, page_focused, key, shift)| {
                let mut router = KeyRouter::default();

                // 1. Option chords without Cmd are NEVER intercepted by slat (Spaceman WM safe).
                let opt_stroke = KeyStroke {
                    key: key.to_string(),
                    modifiers: Modifiers {
                        opt: true,
                        shift,
                        ..Modifiers::default()
                    },
                };
                prop_assert_eq!(
                    router.route(mode, page_focused, &opt_stroke),
                    RouteOutcome::ForwardToPage
                );

                // 2. Cmd+L always preempts regardless of WebInput / PassThrough / page_focused.
                let cmd_l = KeyStroke::cmd("l");
                prop_assert_eq!(
                    router.route(mode, page_focused, &cmd_l),
                    RouteOutcome::Action(Action::OpenOmnibar)
                );

                // 3. Bare printable keys in PassThrough or WebInput always forward to page.
                if key != "Escape"
                    && (mode == InputMode::PassThrough
                        || mode == InputMode::WebInput
                        || page_focused)
                {
                    let bare = KeyStroke::bare(key);
                    prop_assert_eq!(
                        router.route(mode, page_focused, &bare),
                        RouteOutcome::ForwardToPage
                    );
                }
            },
        )
        .check();
    }

    #[test]
    fn key_router_modal_and_override_invariants_pbt() {
        let modal_gen = pbt_gen::one_of([
            pbt_gen::constant(InputMode::Hint),
            pbt_gen::constant(InputMode::Omnibar),
            pbt_gen::constant(InputMode::Find),
            pbt_gen::constant(InputMode::DeadboltPicker),
            pbt_gen::constant(InputMode::PasskeyPrompt),
            pbt_gen::constant(InputMode::Help),
            pbt_gen::constant(InputMode::Settings),
            pbt_gen::constant(InputMode::SpaceManager),
            pbt_gen::constant(InputMode::ContextMenu),
            pbt_gen::constant(InputMode::Downloads),
            pbt_gen::constant(InputMode::Library),
        ]);
        let key_gen = pbt_gen::one_of([
            pbt_gen::constant("a"),
            pbt_gen::constant("b"),
            pbt_gen::constant("d"),
            pbt_gen::constant("i"),
            pbt_gen::constant("j"),
            pbt_gen::constant("l"),
            pbt_gen::constant("y"),
            pbt_gen::constant("?"),
            pbt_gen::constant("Escape"),
        ]);
        let rebind_target_gen = pbt_gen::one_of([
            pbt_gen::constant(("scroll_down", "j", Action::ScrollBy { dx: 0, dy: 80 })),
            pbt_gen::constant(("cycle_width_preset", "r", Action::CycleWidthPreset)),
            pbt_gen::constant(("open_omnibar", "o", Action::OpenOmnibar)),
            pbt_gen::constant(("toggle_shield", "", Action::ToggleShield)),
        ]);
        let unused_bare_gen = pbt_gen::one_of([
            pbt_gen::constant("z"),
            pbt_gen::constant("q"),
            pbt_gen::constant("m"),
        ]);

        property(
            pbt_gen::tuple((
                modal_gen,
                key_gen,
                pbt_gen::bool(),
                rebind_target_gen,
                unused_bare_gen,
            )),
            |_cx, (modal, key, shift, (action_id, old_default, expected_action), new_key)| {
                let mut overrides = KeymapOverrides::default();
                overrides
                    .set_binding(action_id, new_key)
                    .expect("valid rebind");
                let mut router = KeyRouter::new(overrides);

                // 1. Spaceman WM compatibility: Option chords always pass through in every modal.
                let opt_stroke = KeyStroke {
                    key: key.to_string(),
                    modifiers: Modifiers {
                        opt: true,
                        shift,
                        ..Modifiers::default()
                    },
                };
                prop_assert_eq!(
                    router.route(modal, true, &opt_stroke),
                    RouteOutcome::ForwardToPage
                );

                // 2. Non-Cmd keys in modals: Escape exits, Help '?' toggles, nothing leaks to page.
                let bare = KeyStroke {
                    key: key.to_string(),
                    modifiers: Modifiers {
                        shift,
                        ..Modifiers::default()
                    },
                };
                let outcome = router.route(modal, true, &bare);
                if key == "Escape" {
                    prop_assert_eq!(outcome, RouteOutcome::Action(Action::ExitToNormal));
                } else if modal == InputMode::Help && key == "?" {
                    prop_assert_eq!(outcome, RouteOutcome::Action(Action::ToggleHelp));
                } else {
                    prop_assert_eq!(outcome, RouteOutcome::Ignore);
                }

                // 3. Rebinding suppresses old default and activates the new key in Normal mode.
                prop_assert_eq!(
                    router.route(InputMode::Normal, false, &KeyStroke::bare(new_key)),
                    RouteOutcome::Action(expected_action)
                );
                if !old_default.is_empty() {
                    prop_assert_eq!(
                        router.route(InputMode::Normal, false, &KeyStroke::bare(old_default)),
                        RouteOutcome::ForwardToPage
                    );
                }
            },
        )
        .check();
    }

    #[test]
    fn two_key_sequences_and_passthrough_escape() {
        let mut router = KeyRouter::default();
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::bare("g")),
            RouteOutcome::PendingChord
        );
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::bare("g")),
            RouteOutcome::Action(Action::ScrollTop)
        );
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::bare("y")),
            RouteOutcome::PendingChord
        );
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::bare("y")),
            RouteOutcome::Action(Action::CopyUrl)
        );
        assert_eq!(
            router.route(InputMode::PassThrough, false, &KeyStroke::bare("Escape")),
            RouteOutcome::Action(Action::ExitToNormal)
        );
        assert_eq!(
            router.route(InputMode::WebInput, true, &KeyStroke::bare("Escape")),
            RouteOutcome::Action(Action::BlurPageInput)
        );
    }

    #[test]
    fn help_cheatsheet_key_routing() {
        let mut router = KeyRouter::default();
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::bare("?")),
            RouteOutcome::Action(Action::ToggleHelp)
        );
        assert_eq!(
            router.route(InputMode::WebInput, false, &KeyStroke::bare("?")),
            RouteOutcome::ForwardToPage
        );
        assert_eq!(
            router.route(InputMode::Normal, true, &KeyStroke::bare("?")),
            RouteOutcome::ForwardToPage
        );
        assert_eq!(
            router.route(InputMode::PassThrough, false, &KeyStroke::bare("?")),
            RouteOutcome::ForwardToPage
        );
        assert_eq!(
            router.route(InputMode::WebInput, true, &KeyStroke::cmd("?")),
            RouteOutcome::Action(Action::ToggleHelp)
        );
        assert_eq!(
            router.route(InputMode::PassThrough, false, &KeyStroke::cmd_shift("/")),
            RouteOutcome::Action(Action::ToggleHelp)
        );
        assert_eq!(
            router.route(InputMode::Help, false, &KeyStroke::bare("Escape")),
            RouteOutcome::Action(Action::ExitToNormal)
        );
        assert_eq!(
            router.route(InputMode::Help, false, &KeyStroke::bare("?")),
            RouteOutcome::Action(Action::ToggleHelp)
        );
        assert_eq!(
            router.route(InputMode::Help, false, &KeyStroke::bare("j")),
            RouteOutcome::Ignore
        );
    }

    #[test]
    fn settings_key_routing() {
        let mut router = KeyRouter::default();
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::cmd(",")),
            RouteOutcome::Action(Action::ToggleSettings)
        );
        assert_eq!(
            router.route(InputMode::WebInput, true, &KeyStroke::cmd(",")),
            RouteOutcome::Action(Action::ToggleSettings)
        );
        assert_eq!(
            router.route(InputMode::PassThrough, false, &KeyStroke::cmd(",")),
            RouteOutcome::Action(Action::ToggleSettings)
        );
        assert_eq!(
            router.route(InputMode::Settings, false, &KeyStroke::cmd(",")),
            RouteOutcome::Action(Action::ToggleSettings)
        );
        assert_eq!(
            router.route(InputMode::Settings, false, &KeyStroke::bare("Escape")),
            RouteOutcome::Action(Action::ExitToNormal)
        );
        assert_eq!(
            router.route(InputMode::Settings, false, &KeyStroke::bare("a")),
            RouteOutcome::Ignore
        );
    }

    #[test]
    fn space_manager_key_routing() {
        let mut router = KeyRouter::default();
        assert_eq!(
            router.route(InputMode::SpaceManager, false, &KeyStroke::bare("Escape")),
            RouteOutcome::Action(Action::ExitToNormal)
        );
        assert_eq!(
            router.route(InputMode::SpaceManager, false, &KeyStroke::bare("j")),
            RouteOutcome::Ignore
        );
        assert_eq!(
            router.route(InputMode::SpaceManager, false, &KeyStroke::cmd("1")),
            RouteOutcome::Action(Action::SwitchSpace(1))
        );
    }

    #[test]
    fn overview_key_routing() {
        let mut router = KeyRouter::default();
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::bare("z")),
            RouteOutcome::Action(Action::ToggleOverview)
        );
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::cmd_shift("o")),
            RouteOutcome::Action(Action::ToggleOverview)
        );
        assert_eq!(
            router.route(InputMode::WebInput, true, &KeyStroke::cmd_shift("o")),
            RouteOutcome::Action(Action::ToggleOverview)
        );
        assert_eq!(
            router.route(InputMode::PassThrough, false, &KeyStroke::cmd_shift("o")),
            RouteOutcome::Action(Action::ToggleOverview)
        );
        assert_eq!(
            router.route(InputMode::Overview, false, &KeyStroke::cmd_shift("o")),
            RouteOutcome::Action(Action::ToggleOverview)
        );
        assert_eq!(
            router.route(InputMode::Overview, false, &KeyStroke::bare("Escape")),
            RouteOutcome::Action(Action::ExitToNormal)
        );
        assert_eq!(
            router.route(InputMode::Overview, false, &KeyStroke::bare("x")),
            RouteOutcome::Ignore
        );
        assert_eq!(
            router.route(InputMode::Overview, false, &KeyStroke::cmd("2")),
            RouteOutcome::Action(Action::SwitchSpace(2))
        );
        // Option chord still untouched (Spaceman WM).
        let opt_z = KeyStroke {
            key: "z".to_string(),
            modifiers: Modifiers {
                opt: true,
                ..Modifiers::default()
            },
        };
        assert_eq!(
            router.route(InputMode::Overview, false, &opt_z),
            RouteOutcome::ForwardToPage
        );
    }

    #[test]
    fn rebinding_suppresses_old_default_and_activates_new_key() {
        let mut overrides = KeymapOverrides::default();
        overrides.set_binding("reload", "cmd+shift+r").unwrap();
        overrides.set_binding("toggle_shield", "s").unwrap();

        let mut router = KeyRouter::new(overrides);
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::cmd("r")),
            RouteOutcome::ForwardToPage
        );
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::cmd_shift("r")),
            RouteOutcome::Action(Action::Reload)
        );
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::bare("s")),
            RouteOutcome::Action(Action::ToggleShield)
        );

        router.set_overrides(KeymapOverrides::default());
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::cmd("r")),
            RouteOutcome::Action(Action::Reload)
        );
        assert_eq!(
            router.route(InputMode::Normal, false, &KeyStroke::bare("s")),
            RouteOutcome::ForwardToPage
        );
    }
}
