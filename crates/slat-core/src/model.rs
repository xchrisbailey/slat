use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fmt;

/// Maximum number of recently closed Slats kept in the reopen ring buffer.
pub const CLOSED_SLAT_CAP: usize = 25;

/// Unique identifier for a Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SpaceId(pub u64);

impl fmt::Display for SpaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "space:{}", self.0)
    }
}

/// Unique identifier for a Slat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SlatId(pub u64);

impl fmt::Display for SlatId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "slat:{}", self.0)
    }
}

/// Spatial arrangement mode for a Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    #[default]
    Strip,
    Tile,
}

impl LayoutMode {
    pub fn toggled(self) -> Self {
        match self {
            Self::Strip => Self::Tile,
            Self::Tile => Self::Strip,
        }
    }
}

/// Strip width preset for a Slat as a fraction of the viewport width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WidthPreset {
    Half,
    #[default]
    ThreeQuarter,
    Full,
}

impl WidthPreset {
    /// Width fraction of viewport width (`0.50`, `0.75`, or `1.00`).
    pub fn fraction(self) -> f32 {
        match self {
            Self::Half => 0.50,
            Self::ThreeQuarter => 0.75,
            Self::Full => 1.00,
        }
    }

    /// Cycles `Half -> ThreeQuarter -> Full -> Half`.
    pub fn next(self) -> Self {
        match self {
            Self::Half => Self::ThreeQuarter,
            Self::ThreeQuarter => Self::Full,
            Self::Full => Self::Half,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Half => "50%",
            Self::ThreeQuarter => "75%",
            Self::Full => "100%",
        }
    }
}

/// Snapshot of a closed Slat kept for `reopen_closed_slat` (`X` / `Cmd+Shift+T`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClosedSlat {
    pub space_id: SpaceId,
    pub url: String,
    pub title: String,
    pub width_preset: WidthPreset,
    pub zoom_level: f64,
}

/// Runtime and persisted state for a single Slat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlatState {
    pub id: SlatId,
    pub url: String,
    pub title: String,
    pub is_loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub width_preset: WidthPreset,
    pub zoom_level: f64,
    pub blocked_count: u32,
    pub input_focused: bool,
    pub crashed: bool,
}

impl SlatState {
    pub fn new(id: SlatId, url: impl Into<String>) -> Self {
        let url = url.into();
        Self {
            id,
            title: url.clone(),
            url,
            is_loading: false,
            can_go_back: false,
            can_go_forward: false,
            width_preset: WidthPreset::default(),
            zoom_level: 0.0,
            blocked_count: 0,
            input_focused: false,
            crashed: false,
        }
    }
}

/// Storage isolation mode for a Space (`Shared` global profile vs named `Isolated` container).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum SpaceContainer {
    #[default]
    Shared,
    Isolated(String),
}

impl SpaceContainer {
    /// Normalizes a user-supplied container name into a safe lowercase `[a-z0-9_-]` identifier.
    pub fn normalize_id(raw: &str) -> Option<String> {
        let mut out = String::with_capacity(raw.len());
        let mut prev_sep = false;
        for ch in raw.trim().chars() {
            let lower = ch.to_ascii_lowercase();
            if lower.is_ascii_alphanumeric() {
                out.push(lower);
                prev_sep = false;
            } else if matches!(lower, '-' | '_') && !out.is_empty() && !prev_sep {
                out.push(lower);
                prev_sep = true;
            } else if (lower.is_whitespace() || lower == '/') && !out.is_empty() && !prev_sep {
                out.push('-');
                prev_sep = true;
            }
        }
        while out.ends_with(['-', '_']) {
            out.pop();
        }
        if out.is_empty() || out == "shared" {
            return None;
        }
        out.truncate(48);
        Some(out)
    }

    /// Returns the isolated container identifier, or `None` when using the `Shared` profile.
    pub fn isolated_id(&self) -> Option<&str> {
        match self {
            Self::Shared => None,
            Self::Isolated(id) => Some(id.as_str()),
        }
    }

    /// Returns the badge label rendered in the Space rail when isolated.
    pub fn badge_label(&self) -> Option<&str> {
        self.isolated_id()
    }
}

/// State for a single Space containing an ordered list of Slats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpaceState {
    pub id: SpaceId,
    pub name: String,
    pub layout_mode: LayoutMode,
    #[serde(default)]
    pub container: SpaceContainer,
    pub slats: Vec<SlatState>,
    pub focused_slat: Option<SlatId>,
    pub strip_scroll_x: f32,
    pub tile_window_start: usize,
}

impl SpaceState {
    pub fn new(id: SpaceId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            layout_mode: LayoutMode::Strip,
            container: SpaceContainer::Shared,
            slats: Vec::new(),
            focused_slat: None,
            strip_scroll_x: 0.0,
            tile_window_start: 0,
        }
    }

    /// Returns the index of the focused Slat, if present.
    pub fn focused_index(&self) -> Option<usize> {
        let focused = self.focused_slat?;
        self.slats.iter().position(|s| s.id == focused)
    }

    /// Returns a reference to the focused Slat, if present.
    pub fn focused(&self) -> Option<&SlatState> {
        let idx = self.focused_index()?;
        self.slats.get(idx)
    }

    /// Returns a mutable reference to the focused Slat, if present.
    pub fn focused_mut(&mut self) -> Option<&mut SlatState> {
        let idx = self.focused_index()?;
        self.slats.get_mut(idx)
    }
}

/// Top-level browser workspace state across all Spaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceState {
    pub spaces: Vec<SpaceState>,
    pub active_space: SpaceId,
    pub closed_slats: VecDeque<ClosedSlat>,
    pub next_space_id: u64,
    pub next_slat_id: u64,
}

impl WorkspaceState {
    /// Creates a workspace with one default Space (`"Main"`) and one initial Slat.
    pub fn new_with_initial_slat(initial_url: impl Into<String>) -> Self {
        let space_id = SpaceId(1);
        let slat_id = SlatId(1);
        let mut space = SpaceState::new(space_id, "Main");
        space.slats.push(SlatState::new(slat_id, initial_url));
        space.focused_slat = Some(slat_id);
        Self {
            spaces: vec![space],
            active_space: space_id,
            closed_slats: VecDeque::with_capacity(CLOSED_SLAT_CAP),
            next_space_id: 2,
            next_slat_id: 2,
        }
    }

    /// Creates a workspace from persisted spaces (ensuring at least one space exists).
    pub fn from_persisted(mut spaces: Vec<SpaceState>, active_space: Option<SpaceId>) -> Self {
        if spaces.is_empty() {
            return Self::new_with_initial_slat("about:blank");
        }
        let max_space = spaces.iter().map(|s| s.id.0).max().unwrap_or(0);
        let max_slat = spaces
            .iter()
            .flat_map(|s| s.slats.iter().map(|sl| sl.id.0))
            .max()
            .unwrap_or(0);
        for space in &mut spaces {
            if space.focused_slat.is_none()
                || !space.slats.iter().any(|s| Some(s.id) == space.focused_slat)
            {
                space.focused_slat = space.slats.first().map(|s| s.id);
            }
        }
        let active_space = active_space
            .filter(|id| spaces.iter().any(|s| s.id == *id))
            .unwrap_or(spaces[0].id);
        Self {
            spaces,
            active_space,
            closed_slats: VecDeque::with_capacity(CLOSED_SLAT_CAP),
            next_space_id: max_space.saturating_add(1).max(1),
            next_slat_id: max_slat.saturating_add(1).max(1),
        }
    }

    pub fn active_space(&self) -> &SpaceState {
        self.spaces
            .iter()
            .find(|s| s.id == self.active_space)
            .unwrap_or(&self.spaces[0])
    }

    pub fn active_space_mut(&mut self) -> &mut SpaceState {
        let target = self.active_space;
        let idx = self.spaces.iter().position(|s| s.id == target).unwrap_or(0);
        &mut self.spaces[idx]
    }

    pub fn space(&self, id: SpaceId) -> Option<&SpaceState> {
        self.spaces.iter().find(|s| s.id == id)
    }

    pub fn space_mut(&mut self, id: SpaceId) -> Option<&mut SpaceState> {
        self.spaces.iter_mut().find(|s| s.id == id)
    }

    pub fn slat(&self, id: SlatId) -> Option<(&SpaceState, &SlatState)> {
        for space in &self.spaces {
            if let Some(slat) = space.slats.iter().find(|s| s.id == id) {
                return Some((space, slat));
            }
        }
        None
    }

    pub fn slat_mut(&mut self, id: SlatId) -> Option<&mut SlatState> {
        for space in &mut self.spaces {
            if let Some(slat) = space.slats.iter_mut().find(|s| s.id == id) {
                return Some(slat);
            }
        }
        None
    }

    fn alloc_slat_id(&mut self) -> SlatId {
        let id = SlatId(self.next_slat_id);
        self.next_slat_id = self.next_slat_id.saturating_add(1);
        id
    }

    fn alloc_space_id(&mut self) -> SpaceId {
        let id = SpaceId(self.next_space_id);
        self.next_space_id = self.next_space_id.saturating_add(1);
        id
    }

    fn push_closed_slat(&mut self, closed: ClosedSlat) {
        if self.closed_slats.len() >= CLOSED_SLAT_CAP {
            self.closed_slats.pop_front();
        }
        self.closed_slats.push_back(closed);
    }

    /// Opens a new Slat adjacent (immediately to the right) of the focused Slat in `space_id`
    /// (or the active space if `space_id` is `None`), optionally focusing it.
    pub fn open_slat_adjacent(
        &mut self,
        space_id: Option<SpaceId>,
        url: impl Into<String>,
        focus: bool,
    ) -> SlatId {
        let slat_id = self.alloc_slat_id();
        let slat = SlatState::new(slat_id, url);
        let target_space = space_id.unwrap_or(self.active_space);
        if let Some(space) = self.space_mut(target_space) {
            let insert_idx = space
                .focused_index()
                .map(|idx| (idx + 1).min(space.slats.len()))
                .unwrap_or(space.slats.len());
            space.slats.insert(insert_idx, slat);
            if focus || space.focused_slat.is_none() {
                space.focused_slat = Some(slat_id);
            }
        }
        slat_id
    }

    /// Closes `slat_id`, pushing it to the closed-slat ring buffer (cap 25) and updating focus.
    pub fn close_slat(&mut self, slat_id: SlatId) -> Option<ClosedSlat> {
        let mut closed_out = None;
        for space in &mut self.spaces {
            if let Some(pos) = space.slats.iter().position(|s| s.id == slat_id) {
                let removed = space.slats.remove(pos);
                let was_focused = space.focused_slat == Some(slat_id);
                if space.slats.is_empty() {
                    space.focused_slat = None;
                    space.tile_window_start = 0;
                    space.strip_scroll_x = 0.0;
                } else if was_focused {
                    let next_idx = pos.min(space.slats.len() - 1);
                    space.focused_slat = Some(space.slats[next_idx].id);
                }
                if space.tile_window_start >= space.slats.len() && !space.slats.is_empty() {
                    space.tile_window_start = space.slats.len().saturating_sub(1);
                }
                closed_out = Some(ClosedSlat {
                    space_id: space.id,
                    url: removed.url,
                    title: removed.title,
                    width_preset: removed.width_preset,
                    zoom_level: removed.zoom_level,
                });
                break;
            }
        }
        if let Some(ref closed) = closed_out {
            self.push_closed_slat(closed.clone());
        }
        closed_out
    }

    /// Reopens the most recently closed Slat into its original Space (or the active Space if
    /// that Space was deleted), returning `(SpaceId, SlatId)`.
    pub fn reopen_closed_slat(&mut self) -> Option<(SpaceId, SlatId)> {
        let closed = self.closed_slats.pop_back()?;
        let target_space = if self.space(closed.space_id).is_some() {
            closed.space_id
        } else {
            self.active_space
        };
        let slat_id = self.alloc_slat_id();
        let mut slat = SlatState::new(slat_id, closed.url);
        slat.title = closed.title;
        slat.width_preset = closed.width_preset;
        slat.zoom_level = closed.zoom_level;
        if let Some(space) = self.space_mut(target_space) {
            let insert_idx = space
                .focused_index()
                .map(|idx| (idx + 1).min(space.slats.len()))
                .unwrap_or(space.slats.len());
            space.slats.insert(insert_idx, slat);
            space.focused_slat = Some(slat_id);
        }
        self.active_space = target_space;
        Some((target_space, slat_id))
    }

    /// Moves focus by `delta` (e.g., `-1` left, `+1` right) clamped within the active Space.
    pub fn focus_slat_delta(&mut self, delta: i32) -> Option<SlatId> {
        let space = self.active_space_mut();
        if space.slats.is_empty() {
            return None;
        }
        let current = space.focused_index().unwrap_or(0) as isize;
        let max_idx = (space.slats.len() - 1) as isize;
        let next_idx = (current + delta as isize).clamp(0, max_idx) as usize;
        let next_id = space.slats[next_idx].id;
        space.focused_slat = Some(next_id);
        Some(next_id)
    }

    /// Reorders the focused Slat by `delta` positions within the active Space.
    pub fn move_slat_delta(&mut self, delta: i32) -> Option<usize> {
        let space = self.active_space_mut();
        if space.slats.len() < 2 {
            return space.focused_index();
        }
        let current = space.focused_index()?;
        let max_idx = (space.slats.len() - 1) as isize;
        let target = (current as isize + delta as isize).clamp(0, max_idx) as usize;
        if target != current {
            let slat = space.slats.remove(current);
            space.slats.insert(target, slat);
        }
        Some(target)
    }

    /// Cycles the width preset (`50% -> 75% -> 100% -> 50%`) of the focused Slat.
    pub fn cycle_width_preset(&mut self) -> Option<WidthPreset> {
        let slat = self.active_space_mut().focused_mut()?;
        slat.width_preset = slat.width_preset.next();
        Some(slat.width_preset)
    }

    /// Toggles `Strip <-> Tile` layout mode for the active Space.
    pub fn toggle_layout_mode(&mut self) -> LayoutMode {
        let space = self.active_space_mut();
        space.layout_mode = space.layout_mode.toggled();
        space.layout_mode
    }

    /// Switches active Space by `SpaceId`. Returns `true` if the Space exists.
    pub fn switch_space(&mut self, id: SpaceId) -> bool {
        if self.spaces.iter().any(|s| s.id == id) {
            self.active_space = id;
            true
        } else {
            false
        }
    }

    /// Switches active Space by 1-based ordinal (`1..=9`).
    pub fn switch_space_index(&mut self, one_based: usize) -> Option<SpaceId> {
        let idx = one_based.checked_sub(1)?;
        let space = self.spaces.get(idx)?;
        self.active_space = space.id;
        Some(space.id)
    }

    /// Creates a new Space (and focuses it), returning its `SpaceId`.
    pub fn create_space(&mut self, name: impl Into<String>) -> SpaceId {
        let id = self.alloc_space_id();
        let space = SpaceState::new(id, name);
        self.spaces.push(space);
        self.active_space = id;
        id
    }

    /// Renames `id` if non-empty.
    pub fn rename_space(&mut self, id: SpaceId, name: impl Into<String>) -> bool {
        let name = name.into();
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(space) = self.space_mut(id) {
            space.name = trimmed.to_string();
            true
        } else {
            false
        }
    }

    /// Deletes a Space unless it is the last remaining Space in the workspace.
    /// Any Slats inside the deleted Space are pushed onto the closed-slat ring buffer.
    pub fn delete_space(&mut self, id: SpaceId) -> bool {
        if self.spaces.len() <= 1 {
            return false;
        }
        let Some(pos) = self.spaces.iter().position(|s| s.id == id) else {
            return false;
        };
        let removed = self.spaces.remove(pos);
        for slat in removed.slats {
            self.push_closed_slat(ClosedSlat {
                space_id: removed.id,
                url: slat.url,
                title: slat.title,
                width_preset: slat.width_preset,
                zoom_level: slat.zoom_level,
            });
        }
        if self.active_space == id {
            let next_idx = pos.min(self.spaces.len() - 1);
            self.active_space = self.spaces[next_idx].id;
        }
        true
    }

    /// Moves `slat_id` from its current Space into `target_space_id`.
    pub fn move_slat_to_space(&mut self, slat_id: SlatId, target_space_id: SpaceId) -> bool {
        if self.space(target_space_id).is_none() {
            return false;
        }
        let mut extracted: Option<SlatState> = None;
        for space in &mut self.spaces {
            if space.id == target_space_id && space.slats.iter().any(|s| s.id == slat_id) {
                return true;
            }
            if let Some(pos) = space.slats.iter().position(|s| s.id == slat_id) {
                let slat = space.slats.remove(pos);
                if space.focused_slat == Some(slat_id) {
                    space.focused_slat = if space.slats.is_empty() {
                        None
                    } else {
                        Some(space.slats[pos.min(space.slats.len() - 1)].id)
                    };
                }
                extracted = Some(slat);
                break;
            }
        }
        let Some(slat) = extracted else {
            return false;
        };
        if let Some(target) = self.space_mut(target_space_id) {
            target.slats.push(slat);
            target.focused_slat = Some(slat_id);
        }
        true
    }

    /// Sets a Space's storage container. Returns `true` if the Space existed and changed.
    pub fn set_space_container(&mut self, space_id: SpaceId, container: SpaceContainer) -> bool {
        let Some(space) = self.space_mut(space_id) else {
            return false;
        };
        if space.container == container {
            return false;
        }
        space.container = container;
        true
    }

    /// Reorders `id` by `delta` positions within `self.spaces`, clamped cleanly at bounds.
    pub fn move_space_delta(&mut self, id: SpaceId, delta: i32) -> Option<usize> {
        let pos = self.spaces.iter().position(|s| s.id == id)?;
        if self.spaces.len() < 2 {
            return Some(pos);
        }
        let max_idx = (self.spaces.len() - 1) as isize;
        let target = (pos as isize + delta as isize).clamp(0, max_idx) as usize;
        if target != pos {
            let space = self.spaces.remove(pos);
            self.spaces.insert(target, space);
        }
        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_slat_ring_buffer_caps_at_25_and_reopens_lifo() {
        let mut ws = WorkspaceState::new_with_initial_slat("https://0.example");
        for i in 1..=30 {
            let id = ws.open_slat_adjacent(None, format!("https://{i}.example"), true);
            ws.close_slat(id);
        }
        assert_eq!(ws.closed_slats.len(), CLOSED_SLAT_CAP);
        assert_eq!(ws.closed_slats.front().unwrap().url, "https://6.example");
        assert_eq!(ws.closed_slats.back().unwrap().url, "https://30.example");

        let (_space_id, reopened) = ws.reopen_closed_slat().unwrap();
        assert_eq!(ws.slat(reopened).unwrap().1.url, "https://30.example");
        assert_eq!(ws.closed_slats.len(), CLOSED_SLAT_CAP - 1);
    }

    #[test]
    fn space_crud_and_slat_move() {
        let mut ws = WorkspaceState::new_with_initial_slat("https://a.example");
        let s1 = ws.active_space;
        let slat_a = ws.active_space().slats[0].id;
        assert!(!ws.delete_space(s1)); // Cannot delete last space

        let s2 = ws.create_space("Research");
        assert_eq!(ws.active_space, s2);
        assert!(ws.rename_space(s2, "Deep Research"));
        assert_eq!(ws.space(s2).unwrap().name, "Deep Research");

        assert!(ws.move_slat_to_space(slat_a, s2));
        assert!(ws.space(s1).unwrap().slats.is_empty());
        assert_eq!(ws.space(s2).unwrap().slats.len(), 1);
        assert_eq!(ws.space(s2).unwrap().focused_slat, Some(slat_a));

        assert!(ws.delete_space(s2));
        assert_eq!(ws.active_space, s1);
    }

    #[test]
    fn space_container_normalization_and_state_switch() {
        assert_eq!(SpaceContainer::normalize_id("Work"), Some("work".into()));
        assert_eq!(
            SpaceContainer::normalize_id("  Dev / Labs_2 "),
            Some("dev-labs_2".into())
        );
        assert_eq!(SpaceContainer::normalize_id("shared"), None);
        assert_eq!(SpaceContainer::normalize_id("...///"), None);

        let mut ws = WorkspaceState::new_with_initial_slat("https://a.example");
        let s1 = ws.active_space;
        assert_eq!(ws.active_space().container, SpaceContainer::Shared);
        assert!(ws.set_space_container(s1, SpaceContainer::Isolated("work".into())));
        assert!(!ws.set_space_container(s1, SpaceContainer::Isolated("work".into())));
        assert_eq!(ws.active_space().container.isolated_id(), Some("work"));
        assert!(ws.set_space_container(s1, SpaceContainer::Shared));
        assert_eq!(ws.active_space().container.isolated_id(), None);
    }

    #[test]
    fn space_reorder_clamps_bounds() {
        let mut ws = WorkspaceState::new_with_initial_slat("https://a.example");
        let s1 = ws.active_space;
        assert_eq!(ws.move_space_delta(s1, -1), Some(0));

        let s2 = ws.create_space("Dev");
        let s3 = ws.create_space("Docs");
        assert_eq!(
            ws.spaces.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![s1, s2, s3]
        );

        assert_eq!(ws.move_space_delta(s3, -1), Some(1));
        assert_eq!(ws.move_space_delta(s3, -1), Some(0));
        assert_eq!(ws.move_space_delta(s3, -5), Some(0));
        assert_eq!(
            ws.spaces.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![s3, s1, s2]
        );

        assert_eq!(ws.move_space_delta(s3, 2), Some(2));
        assert_eq!(ws.move_space_delta(s3, 5), Some(2));
        assert_eq!(
            ws.spaces.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![s1, s2, s3]
        );
        assert_eq!(ws.move_space_delta(SpaceId(999), 1), None);
    }

    #[test]
    fn workspace_space_and_slat_state_machine_pbt() {
        use std::collections::HashSet;
        use tear_pbt::r#gen as pbt_gen;
        use tear_pbt::prelude::*;

        #[derive(Debug, Clone)]
        enum Op {
            CreateSpace(String),
            RenameSpace(usize, String),
            DeleteSpace(usize),
            MoveSpaceDelta(usize, i32),
            SetContainer(usize, Option<String>),
            OpenSlat(usize),
            CloseSlat(usize),
            ReopenClosed,
            MoveSlat(usize, usize),
            SwitchSpace(usize),
            FocusDelta(i32),
            ToggleLayout,
        }

        let name_gen = pbt_gen::one_of([
            pbt_gen::constant("Work".to_string()),
            pbt_gen::constant("Dev / 2".to_string()),
            pbt_gen::constant("  ".to_string()),
            pbt_gen::constant("Docs".to_string()),
        ]);
        let container_gen = pbt_gen::one_of([
            pbt_gen::constant(None),
            pbt_gen::constant(Some("work".to_string())),
            pbt_gen::constant(Some("Personal Labs".to_string())),
            pbt_gen::constant(Some("shared".to_string())),
            pbt_gen::constant(Some("///".to_string())),
        ]);
        let idx_gen = pbt_gen::usize_range(0..=5);
        let delta_gen = pbt_gen::one_of([
            pbt_gen::constant(-2),
            pbt_gen::constant(-1),
            pbt_gen::constant(0),
            pbt_gen::constant(1),
            pbt_gen::constant(2),
        ]);

        let op_gen = pbt_gen::one_of([
            name_gen.clone().map(Op::CreateSpace),
            pbt_gen::tuple((idx_gen.clone(), name_gen)).map(|(i, n)| Op::RenameSpace(i, n)),
            idx_gen.clone().map(Op::DeleteSpace),
            pbt_gen::tuple((idx_gen.clone(), delta_gen.clone()))
                .map(|(i, d)| Op::MoveSpaceDelta(i, d)),
            pbt_gen::tuple((idx_gen.clone(), container_gen)).map(|(i, c)| Op::SetContainer(i, c)),
            idx_gen.clone().map(Op::OpenSlat),
            idx_gen.clone().map(Op::CloseSlat),
            pbt_gen::constant(Op::ReopenClosed),
            pbt_gen::tuple((idx_gen.clone(), idx_gen.clone())).map(|(s, t)| Op::MoveSlat(s, t)),
            idx_gen.map(Op::SwitchSpace),
            delta_gen.map(Op::FocusDelta),
            pbt_gen::constant(Op::ToggleLayout),
        ]);

        property(pbt_gen::vec(op_gen, 1..=35), |_cx, ops| {
            let mut ws = WorkspaceState::new_with_initial_slat("https://example.org");

            for op in ops {
                let space_ids: Vec<SpaceId> = ws.spaces.iter().map(|s| s.id).collect();
                let all_slat_ids: Vec<SlatId> = ws
                    .spaces
                    .iter()
                    .flat_map(|sp| sp.slats.iter().map(|sl| sl.id))
                    .collect();

                match op {
                    Op::CreateSpace(name) => {
                        ws.create_space(name);
                    }
                    Op::RenameSpace(i, name) => {
                        let id = space_ids[i % space_ids.len()];
                        ws.rename_space(id, name);
                    }
                    Op::DeleteSpace(i) => {
                        let id = space_ids[i % space_ids.len()];
                        ws.delete_space(id);
                    }
                    Op::MoveSpaceDelta(i, d) => {
                        let id = space_ids[i % space_ids.len()];
                        ws.move_space_delta(id, d);
                    }
                    Op::SetContainer(i, raw) => {
                        let id = space_ids[i % space_ids.len()];
                        let container = match raw.as_deref().and_then(SpaceContainer::normalize_id)
                        {
                            Some(norm) => {
                                prop_assert_eq!(
                                    SpaceContainer::normalize_id(&norm),
                                    Some(norm.clone())
                                );
                                SpaceContainer::Isolated(norm)
                            }
                            None => SpaceContainer::Shared,
                        };
                        ws.set_space_container(id, container);
                    }
                    Op::OpenSlat(i) => {
                        let target = space_ids[i % space_ids.len()];
                        ws.open_slat_adjacent(Some(target), "https://rust-lang.org", i % 2 == 0);
                    }
                    Op::CloseSlat(i) => {
                        if !all_slat_ids.is_empty() {
                            let sid = all_slat_ids[i % all_slat_ids.len()];
                            ws.close_slat(sid);
                        }
                    }
                    Op::ReopenClosed => {
                        ws.reopen_closed_slat();
                    }
                    Op::MoveSlat(si, ti) => {
                        if !all_slat_ids.is_empty() {
                            let sid = all_slat_ids[si % all_slat_ids.len()];
                            let tid = space_ids[ti % space_ids.len()];
                            ws.move_slat_to_space(sid, tid);
                        }
                    }
                    Op::SwitchSpace(i) => {
                        let id = space_ids[i % space_ids.len()];
                        ws.switch_space(id);
                    }
                    Op::FocusDelta(d) => {
                        ws.focus_slat_delta(d);
                    }
                    Op::ToggleLayout => {
                        ws.toggle_layout_mode();
                    }
                }

                // State machine invariants checked after every step:
                prop_assert!(!ws.spaces.is_empty());
                prop_assert!(ws.space(ws.active_space).is_some());
                prop_assert!(ws.closed_slats.len() <= CLOSED_SLAT_CAP);

                let mut seen_spaces = HashSet::new();
                let mut seen_slats = HashSet::new();
                for sp in &ws.spaces {
                    prop_assert!(seen_spaces.insert(sp.id));
                    match sp.focused_slat {
                        None => prop_assert!(sp.slats.is_empty()),
                        Some(f) => prop_assert!(sp.slats.iter().any(|s| s.id == f)),
                    }
                    for sl in &sp.slats {
                        prop_assert!(seen_slats.insert(sl.id));
                    }
                }
            }
        })
        .check();
    }
}
