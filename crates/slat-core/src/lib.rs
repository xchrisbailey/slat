#![forbid(unsafe_code)]
//! Pure domain state machine, spatial Strip & Tile layout geometry, Hint labeler,
//! Dual-Layer KeyRouter, config loader, and SQLite WAL + FTS5 persistence.

pub mod config;
pub mod hints;
pub mod keymap;
pub mod layout;
pub mod model;
pub mod store;

pub use config::{
    AccentColor, Config, CornerRadius, KEYBINDING_SPECS, KeybindingCategory, KeybindingSpec,
    KeymapOverrides, RailPosition, SlatGap, ThemeMode, ThemePreset, UiFont, UiFontSize,
    WindowPadding,
};
pub use hints::{
    HINT_ALPHABET, HintEntry, HintSession, HintStep, HintTarget, OverviewHintEntry,
    OverviewHintSession, OverviewHintStep, generate_hint_labels,
};
pub use keymap::{Action, InputMode, KeyRouter, KeyStroke, Modifiers, RouteOutcome};
pub use layout::{
    OVERVIEW_MIN_CARD_HEIGHT, OverviewCardRect, OverviewLayout, SlatRect, StripLayout, TileLayout,
    TilePagination, compute_overview_layout, compute_strip_layout, compute_tile_layout,
    ensure_focused_visible,
};
pub use model::{
    CLOSED_SLAT_CAP, ClosedSlat, LayoutMode, SlatId, SlatState, SpaceContainer, SpaceId,
    SpaceState, WidthPreset, WorkspaceState,
};
pub use store::{
    BookmarkRecord, DownloadRecord, DownloadStatus, HistoryHit, ResolvedInput, SitePref, Store,
    StoreError, resolve_omnibar_input,
};
