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
    Omnibar,
    Find,
    DeadboltPicker,
    PasskeyPrompt,
    Help,
    Settings,
    SpaceManager,
    ContextMenu,
}

impl InputMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::WebInput => "WEB INPUT",
            Self::PassThrough => "PASS-THROUGH",
            Self::Hint => "HINT",
            Self::Omnibar => "OMNIBAR",
            Self::Find => "FIND",
            Self::DeadboltPicker => "DEADBOLT",
            Self::PasskeyPrompt => "PASSKEY",
            Self::Help => "HELP",
            Self::Settings => "SETTINGS",
            Self::SpaceManager => "SPACES",
            Self::ContextMenu => "MENU",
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
    ToggleHelp,
    ToggleSettings,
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
                | InputMode::Omnibar
                | InputMode::Find
                | InputMode::DeadboltPicker
                | InputMode::PasskeyPrompt
                | InputMode::Help
                | InputMode::Settings
                | InputMode::SpaceManager
                | InputMode::ContextMenu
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
            "G" => RouteOutcome::Action(Action::ScrollBottom),
            "j" => RouteOutcome::Action(Action::ScrollBy { dx: 0, dy: 80 }),
            "k" => RouteOutcome::Action(Action::ScrollBy { dx: 0, dy: -80 }),
            "h" => RouteOutcome::Action(Action::ScrollBy { dx: -80, dy: 0 }),
            "l" => RouteOutcome::Action(Action::ScrollBy { dx: 80, dy: 0 }),
            "d" => RouteOutcome::Action(Action::ScrollBy { dx: 0, dy: 320 }),
            "u" => RouteOutcome::Action(Action::ScrollBy { dx: 0, dy: -320 }),
            "H" => RouteOutcome::Action(Action::GoBack),
            "L" => RouteOutcome::Action(Action::GoForward),
            "[" => RouteOutcome::Action(Action::FocusSlatDelta(-1)),
            "]" => RouteOutcome::Action(Action::FocusSlatDelta(1)),
            "{" => RouteOutcome::Action(Action::MoveSlatDelta(-1)),
            "}" => RouteOutcome::Action(Action::MoveSlatDelta(1)),
            "t" => RouteOutcome::Action(Action::ToggleLayoutMode),
            "r" => RouteOutcome::Action(Action::CycleWidthPreset),
            "o" => RouteOutcome::Action(Action::OpenOmnibar),
            "O" => RouteOutcome::Action(Action::OpenOmnibarNewSlat),
            "x" => RouteOutcome::Action(Action::CloseSlat),
            "X" => RouteOutcome::Action(Action::ReopenClosedSlat),
            "f" => RouteOutcome::Action(Action::EnterHintMode { new_slat: false }),
            "F" => RouteOutcome::Action(Action::EnterHintMode { new_slat: true }),
            "i" => RouteOutcome::Action(Action::EnterPassThrough),
            "?" => RouteOutcome::Action(Action::ToggleHelp),
            "Escape" => RouteOutcome::Action(Action::ExitToNormal),
            _ => RouteOutcome::ForwardToPage,
        }
    }

    fn route_cmd(&self, key: &str, mods: Modifiers) -> Option<Action> {
        let lower = key.to_ascii_lowercase();
        match (lower.as_str(), mods.shift) {
            ("escape", _) => Some(Action::ExitToNormal),
            ("l", false) => Some(Action::OpenOmnibar),
            ("k", false) => Some(Action::OpenSpaceSwitcher),
            ("t", false) => Some(Action::NewSlat),
            ("t", true) => Some(Action::ReopenClosedSlat),
            ("w", false) => Some(Action::CloseSlat),
            ("r", false) => Some(Action::Reload),
            ("f", false) => Some(Action::OpenFind),
            ("p", true) => Some(Action::OpenDeadboltPicker),
            ("?", _) | ("/", true) => Some(Action::ToggleHelp),
            (",", false) => Some(Action::ToggleSettings),
            ("[", false) => Some(Action::FocusSlatDelta(-1)),
            ("]", false) => Some(Action::FocusSlatDelta(1)),
            ("{", true) | ("[", true) => Some(Action::MoveSlatDelta(-1)),
            ("}", true) | ("]", true) => Some(Action::MoveSlatDelta(1)),
            ("=", _) | ("+", _) => Some(Action::ZoomIn),
            ("-", false) => Some(Action::ZoomOut),
            ("0", false) => Some(Action::ZoomReset),
            ("q", false) => Some(Action::Quit),
            ("1", false) => Some(Action::SwitchSpace(1)),
            ("2", false) => Some(Action::SwitchSpace(2)),
            ("3", false) => Some(Action::SwitchSpace(3)),
            ("4", false) => Some(Action::SwitchSpace(4)),
            ("5", false) => Some(Action::SwitchSpace(5)),
            ("6", false) => Some(Action::SwitchSpace(6)),
            ("7", false) => Some(Action::SwitchSpace(7)),
            ("8", false) => Some(Action::SwitchSpace(8)),
            ("9", false) => Some(Action::SwitchSpace(9)),
            _ => None,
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
}
