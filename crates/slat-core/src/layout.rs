use crate::model::{SlatId, SpaceState};

/// Computed viewport-relative rectangle for a Slat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlatRect {
    pub slat_id: SlatId,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub visible: bool,
    pub preload: bool,
    pub focused: bool,
}

/// Output of `compute_strip_layout`.
#[derive(Debug, Clone, PartialEq)]
pub struct StripLayout {
    pub rects: Vec<SlatRect>,
    pub content_width: f32,
    pub max_scroll_x: f32,
    pub scroll_x: f32,
}

/// Pagination metadata for adaptive Tile mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TilePagination {
    /// 0-based inclusive start index of the visible Tile window.
    pub start_index: usize,
    /// 0-based exclusive end index of the visible Tile window.
    pub end_index: usize,
    /// Total Slats in the Space.
    pub total: usize,
}

impl TilePagination {
    /// Human-friendly pagination pill string when `total > 4` (e.g. `"2–5 of 7"`).
    pub fn pill_text(self) -> Option<String> {
        if self.total <= 4 || self.start_index >= self.end_index {
            return None;
        }
        Some(format!(
            "{}–{} of {}",
            self.start_index + 1,
            self.end_index,
            self.total
        ))
    }
}

/// Output of `compute_tile_layout`.
#[derive(Debug, Clone, PartialEq)]
pub struct TileLayout {
    pub rects: Vec<SlatRect>,
    pub pagination: TilePagination,
}

fn sanitize_dim(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 1.0 }
}

fn sanitize_gap(gap: f32) -> f32 {
    if gap.is_finite() && gap >= 0.0 {
        gap
    } else {
        0.0
    }
}

/// Computes horizontal Strip rects for every Slat in `space`, plus `visible` and `± 1 slat`
/// `preload` flags relative to `space.strip_scroll_x`.
pub fn compute_strip_layout(
    space: &SpaceState,
    viewport_w: f32,
    viewport_h: f32,
    gap: f32,
) -> StripLayout {
    let vw = sanitize_dim(viewport_w);
    let vh = sanitize_dim(viewport_h);
    let gap = sanitize_gap(gap);

    if space.slats.is_empty() {
        return StripLayout {
            rects: Vec::new(),
            content_width: 0.0,
            max_scroll_x: 0.0,
            scroll_x: 0.0,
        };
    }

    let mut positions: Vec<(f32, f32)> = Vec::with_capacity(space.slats.len());
    let mut cursor_x = 0.0_f32;
    for (idx, slat) in space.slats.iter().enumerate() {
        if idx > 0 {
            cursor_x += gap;
        }
        let w = (vw * slat.width_preset.fraction()).max(1.0);
        positions.push((cursor_x, w));
        cursor_x += w;
    }

    let content_width = cursor_x;
    let max_scroll_x = (content_width - vw).max(0.0);
    let scroll_x = if space.strip_scroll_x.is_finite() {
        space.strip_scroll_x.clamp(0.0, max_scroll_x)
    } else {
        0.0
    };

    let mut visible_indices: Vec<bool> = Vec::with_capacity(space.slats.len());
    for &(world_x, w) in &positions {
        let screen_left = world_x - scroll_x;
        let screen_right = screen_left + w;
        let is_visible = screen_right > 0.0 && screen_left < vw;
        visible_indices.push(is_visible);
    }

    let first_vis = visible_indices.iter().position(|&v| v);
    let last_vis = visible_indices.iter().rposition(|&v| v);

    let rects = space
        .slats
        .iter()
        .enumerate()
        .map(|(idx, slat)| {
            let (world_x, w) = positions[idx];
            let visible = visible_indices[idx];
            let preload = match (first_vis, last_vis) {
                (Some(first), Some(last)) => idx + 1 >= first && idx <= last + 1 && !visible,
                _ => false,
            };
            SlatRect {
                slat_id: slat.id,
                x: world_x - scroll_x,
                y: 0.0,
                width: w,
                height: vh,
                visible,
                preload,
                focused: space.focused_slat == Some(slat.id),
            }
        })
        .collect();

    StripLayout {
        rects,
        content_width,
        max_scroll_x,
        scroll_x,
    }
}

/// Computes the target `strip_scroll_x` so the focused Slat is completely visible inside
/// `[scroll_x, scroll_x + viewport_w]` (or aligned to the left edge if wider than viewport).
pub fn ensure_focused_visible(space: &SpaceState, viewport_w: f32, gap: f32) -> f32 {
    let vw = sanitize_dim(viewport_w);
    let gap = sanitize_gap(gap);
    if space.slats.is_empty() {
        return 0.0;
    }

    let mut cursor_x = 0.0_f32;
    let mut focused_span: Option<(f32, f32)> = None;
    for (idx, slat) in space.slats.iter().enumerate() {
        if idx > 0 {
            cursor_x += gap;
        }
        let w = (vw * slat.width_preset.fraction()).max(1.0);
        if space.focused_slat == Some(slat.id) {
            focused_span = Some((cursor_x, cursor_x + w));
        }
        cursor_x += w;
    }

    let max_scroll_x = (cursor_x - vw).max(0.0);
    let current = if space.strip_scroll_x.is_finite() {
        space.strip_scroll_x.clamp(0.0, max_scroll_x)
    } else {
        0.0
    };

    let Some((left, right)) = focused_span else {
        return current;
    };

    let width = right - left;
    let target = if width >= vw || left < current {
        left
    } else if right > current + vw {
        right - vw
    } else {
        current
    };

    target.clamp(0.0, max_scroll_x)
}

/// Computes adaptive Tile layout (`1`: full, `2`: `1×2`, `3`: `1+2`, `4`: `2×2`,
/// `5+`: sliding 4-Slat window anchored around the focused Slat).
///
/// Returned `rects` contains every Slat in `space`, with at most 4 marked `visible: true`.
pub fn compute_tile_layout(
    space: &SpaceState,
    viewport_w: f32,
    viewport_h: f32,
    gap: f32,
) -> TileLayout {
    let vw = sanitize_dim(viewport_w);
    let vh = sanitize_dim(viewport_h);
    let gap = sanitize_gap(gap)
        .min((vw - 2.0).max(0.0))
        .min((vh - 2.0).max(0.0));
    let total = space.slats.len();

    if total == 0 {
        return TileLayout {
            rects: Vec::new(),
            pagination: TilePagination {
                start_index: 0,
                end_index: 0,
                total: 0,
            },
        };
    }

    let window_len = total.min(4);
    let max_start = total - window_len;
    let mut start = space.tile_window_start.min(max_start);
    if let Some(focused_idx) = space.focused_index() {
        if focused_idx < start {
            start = focused_idx;
        } else if focused_idx >= start + window_len {
            start = focused_idx + 1 - window_len;
        }
    }
    let end = start + window_len;

    let visible_slots: Vec<(f32, f32, f32, f32)> = match window_len {
        1 => vec![(0.0, 0.0, vw, vh)],
        2 => {
            let w = ((vw - gap) * 0.5).max(1.0);
            vec![(0.0, 0.0, w, vh), (w + gap, 0.0, vw - (w + gap), vh)]
        }
        3 => {
            let left_w = ((vw - gap) * 0.5).max(1.0);
            let right_x = left_w + gap;
            let right_w = (vw - right_x).max(1.0);
            let top_h = ((vh - gap) * 0.5).max(1.0);
            let bottom_y = top_h + gap;
            let bottom_h = (vh - bottom_y).max(1.0);
            vec![
                (0.0, 0.0, left_w, vh),
                (right_x, 0.0, right_w, top_h),
                (right_x, bottom_y, right_w, bottom_h),
            ]
        }
        _ => {
            let left_w = ((vw - gap) * 0.5).max(1.0);
            let right_x = left_w + gap;
            let right_w = (vw - right_x).max(1.0);
            let top_h = ((vh - gap) * 0.5).max(1.0);
            let bottom_y = top_h + gap;
            let bottom_h = (vh - bottom_y).max(1.0);
            vec![
                (0.0, 0.0, left_w, top_h),
                (right_x, 0.0, right_w, top_h),
                (0.0, bottom_y, left_w, bottom_h),
                (right_x, bottom_y, right_w, bottom_h),
            ]
        }
    };

    let rects = space
        .slats
        .iter()
        .enumerate()
        .map(|(idx, slat)| {
            let focused = space.focused_slat == Some(slat.id);
            if idx >= start && idx < end {
                let (x, y, width, height) = visible_slots[idx - start];
                SlatRect {
                    slat_id: slat.id,
                    x,
                    y,
                    width,
                    height,
                    visible: true,
                    preload: false,
                    focused,
                }
            } else {
                let preload = (start > 0 && idx + 1 == start) || idx == end;
                SlatRect {
                    slat_id: slat.id,
                    x: 0.0,
                    y: 0.0,
                    width: 0.0,
                    height: 0.0,
                    visible: false,
                    preload,
                    focused,
                }
            }
        })
        .collect();

    TileLayout {
        rects,
        pagination: TilePagination {
            start_index: start,
            end_index: end,
            total,
        },
    }
}

/// Minimum readable card height in points for Space Overview before vertical scrolling kicks in.
pub const OVERVIEW_MIN_CARD_HEIGHT: f32 = 148.0;

/// Minimum card width in points before adaptive Overview columns step down for narrow viewports.
const OVERVIEW_MIN_CARD_WIDTH: f32 = 180.0;

/// Computed grid-relative rectangle for a Slat card in Space Overview.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverviewCardRect {
    pub slat_id: SlatId,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub col: usize,
    pub row: usize,
    pub focused: bool,
}

/// Output of [`compute_overview_layout`].
#[derive(Debug, Clone, PartialEq)]
pub struct OverviewLayout {
    pub cards: Vec<OverviewCardRect>,
    pub cols: usize,
    pub rows: usize,
    pub content_height: f32,
}

/// Computes a pure, deterministic floating grid layout for all Slats in `space`.
///
/// Adaptive columns: `1 -> 1`, `2–4 -> 2`, `5–9 -> 3`, `10+ -> 4` (clamped down on narrow
/// viewports so cards stay at least ~180pt wide). Rows overflow vertically once cards would
/// shrink below [`OVERVIEW_MIN_CARD_HEIGHT`].
pub fn compute_overview_layout(
    space: &SpaceState,
    viewport_w: f32,
    viewport_h: f32,
    gap: f32,
) -> OverviewLayout {
    let total = space.slats.len();
    if total == 0 {
        return OverviewLayout {
            cards: Vec::new(),
            cols: 0,
            rows: 0,
            content_height: 0.0,
        };
    }

    let vw = sanitize_dim(viewport_w);
    let vh = sanitize_dim(viewport_h);
    let gap = sanitize_gap(gap).min((vw - 2.0).max(0.0));

    let mut cols = match total {
        1 => 1,
        2..=4 => 2,
        5..=9 => 3,
        _ => 4,
    };
    while cols > 1 {
        let candidate_w = (vw - gap * ((cols - 1) as f32)) / (cols as f32);
        if candidate_w >= OVERVIEW_MIN_CARD_WIDTH {
            break;
        }
        cols -= 1;
    }

    let rows = total.div_ceil(cols);
    let (card_w, card_h) = if total == 1 {
        let w = (vw * 0.72).clamp(240.0_f32.min(vw), vw);
        let h = (vh * 0.78).clamp(OVERVIEW_MIN_CARD_HEIGHT.min(vh), vh);
        (w.max(1.0), h.max(1.0))
    } else {
        let w = ((vw - gap * (cols.saturating_sub(1) as f32)) / (cols as f32)).max(1.0);
        let avail_h = (vh - gap * (rows.saturating_sub(1) as f32)) / (rows as f32);
        let max_card_h = (w * 0.72).max(OVERVIEW_MIN_CARD_HEIGHT);
        let h = avail_h.min(max_card_h).max(OVERVIEW_MIN_CARD_HEIGHT);
        (w, h)
    };

    let grid_h = (rows as f32) * card_h + (rows.saturating_sub(1) as f32) * gap;
    let offset_y = if grid_h < vh {
        ((vh - grid_h) * 0.5).max(0.0)
    } else {
        0.0
    };

    let mut cards = Vec::with_capacity(total);
    for (idx, slat) in space.slats.iter().enumerate() {
        let row = idx / cols;
        let col = idx % cols;
        let row_start = row * cols;
        let row_count = (total - row_start).min(cols);
        let row_w = (row_count as f32) * card_w + (row_count.saturating_sub(1) as f32) * gap;
        let row_x0 = ((vw - row_w) * 0.5).max(0.0);
        let x = row_x0 + (col as f32) * (card_w + gap);
        let y = offset_y + (row as f32) * (card_h + gap);
        cards.push(OverviewCardRect {
            slat_id: slat.id,
            x,
            y,
            width: card_w,
            height: card_h,
            col,
            row,
            focused: space.focused_slat == Some(slat.id),
        });
    }

    OverviewLayout {
        cards,
        cols,
        rows,
        content_height: offset_y + grid_h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{SlatState, SpaceId, SpaceState, WidthPreset};
    use tear_pbt::r#gen as pbt_gen;
    use tear_pbt::prelude::*;

    fn make_space(
        presets: &[WidthPreset],
        focused_idx: usize,
        scroll_x: f32,
        tile_start: usize,
    ) -> SpaceState {
        let mut space = SpaceState::new(SpaceId(1), "Test");
        for (i, preset) in presets.iter().enumerate() {
            let mut slat = SlatState::new(SlatId((i + 1) as u64), format!("https://{i}.example"));
            slat.width_preset = *preset;
            space.slats.push(slat);
        }
        if !space.slats.is_empty() {
            space.focused_slat = Some(space.slats[focused_idx.min(space.slats.len() - 1)].id);
        }
        space.strip_scroll_x = scroll_x;
        space.tile_window_start = tile_start;
        space
    }

    fn rects_overlap(a: &SlatRect, b: &SlatRect) -> bool {
        const EPS: f32 = 1e-3;
        a.x + EPS < b.x + b.width
            && b.x + EPS < a.x + a.width
            && a.y + EPS < b.y + b.height
            && b.y + EPS < a.y + a.height
    }

    #[test]
    fn strip_layout_and_scroll_framing_pbt() {
        let preset_gen = pbt_gen::one_of([
            pbt_gen::constant(WidthPreset::Half),
            pbt_gen::constant(WidthPreset::ThreeQuarter),
            pbt_gen::constant(WidthPreset::Full),
        ]);
        let strip_gen = pbt_gen::tuple((
            pbt_gen::vec(preset_gen, 1..=12),
            pbt_gen::usize_range(0..=11),
            pbt_gen::f32_range(400.0..=2400.0),
            pbt_gen::f32_range(300.0..=1600.0),
            pbt_gen::f32_range(0.0..=24.0),
            pbt_gen::f32_range(0.0..=4000.0),
        ));

        property(
            strip_gen,
            |_cx, (presets, focus_raw, vw, vh, gap, initial_scroll)| {
                let focus_idx = focus_raw % presets.len();
                let mut space = make_space(&presets, focus_idx, initial_scroll, 0);
                let target_scroll = ensure_focused_visible(&space, vw, gap);
                space.strip_scroll_x = target_scroll;

                let layout = compute_strip_layout(&space, vw, vh, gap);
                prop_assert!(
                    layout.scroll_x >= 0.0 && layout.scroll_x <= layout.max_scroll_x + 1e-3
                );
                let focused_rect = layout.rects.iter().find(|r| r.focused).unwrap();
                prop_assert!(
                    focused_rect.visible,
                    "focused slat must be visible after framing"
                );
                prop_assert!(focused_rect.x >= -1e-2);
                prop_assert!(focused_rect.x + focused_rect.width <= vw + 1e-2);
            },
        )
        .check();
    }

    #[test]
    fn tile_layout_invariants_pbt() {
        let preset_gen = pbt_gen::constant(WidthPreset::ThreeQuarter);
        let tile_gen = pbt_gen::tuple((
            pbt_gen::vec(preset_gen, 1..=10),
            pbt_gen::usize_range(0..=9),
            pbt_gen::usize_range(0..=9),
            pbt_gen::f32_range(320.0..=2400.0),
            pbt_gen::f32_range(240.0..=1600.0),
            pbt_gen::f32_range(0.0..=20.0),
        ));

        property(
            tile_gen,
            |_cx, (presets, focus_raw, tile_start, vw, vh, gap)| {
                let focus_idx = focus_raw % presets.len();
                let space = make_space(&presets, focus_idx, 0.0, tile_start);
                let layout = compute_tile_layout(&space, vw, vh, gap);

                let visible: Vec<&SlatRect> = layout.rects.iter().filter(|r| r.visible).collect();
                prop_assert!(visible.len() <= 4);
                prop_assert_eq!(visible.len(), presets.len().min(4));
                prop_assert!(
                    visible.iter().any(|r| r.focused),
                    "focused slat must be visible in Tile window"
                );

                for rect in &visible {
                    prop_assert!(rect.x >= -1e-3 && rect.y >= -1e-3);
                    prop_assert!(rect.width > 0.0 && rect.height > 0.0);
                    prop_assert!(rect.x + rect.width <= vw + 1e-3);
                    prop_assert!(rect.y + rect.height <= vh + 1e-3);
                }

                for i in 0..visible.len() {
                    for j in (i + 1)..visible.len() {
                        prop_assert!(
                            !rects_overlap(visible[i], visible[j]),
                            "tile rects must not overlap"
                        );
                    }
                }
            },
        )
        .check();
    }

    #[test]
    fn tile_pagination_pill_for_more_than_four_slats() {
        let presets = vec![WidthPreset::Half; 7];
        let space = make_space(&presets, 3, 0.0, 1);
        let layout = compute_tile_layout(&space, 1200.0, 800.0, 8.0);
        assert_eq!(layout.pagination.pill_text().as_deref(), Some("2–5 of 7"));
    }

    fn overview_cards_overlap(a: &OverviewCardRect, b: &OverviewCardRect) -> bool {
        const EPS: f32 = 1e-3;
        a.x + EPS < b.x + b.width
            && b.x + EPS < a.x + a.width
            && a.y + EPS < b.y + b.height
            && b.y + EPS < a.y + a.height
    }

    #[test]
    fn overview_layout_invariants_pbt() {
        let overview_gen = pbt_gen::tuple((
            pbt_gen::usize_range(1..=24),
            pbt_gen::usize_range(0..=23),
            pbt_gen::f32_range(260.0..=2400.0),
            pbt_gen::f32_range(220.0..=1600.0),
            pbt_gen::f32_range(0.0..=28.0),
        ));

        property(overview_gen, |_cx, (count, focus_raw, vw, vh, gap)| {
            let presets = vec![WidthPreset::ThreeQuarter; count];
            let focus_idx = focus_raw % count;
            let space = make_space(&presets, focus_idx, 0.0, 0);
            let layout = compute_overview_layout(&space, vw, vh, gap);

            prop_assert_eq!(layout.cards.len(), count);
            prop_assert!(layout.cols >= 1 && layout.rows >= 1);
            prop_assert!(layout.content_height >= 0.0);

            // Deterministic ordering preserved and exactly one focused card.
            for (i, card) in layout.cards.iter().enumerate() {
                prop_assert_eq!(card.slat_id, space.slats[i].id);
                prop_assert_eq!(card.focused, Some(card.slat_id) == space.focused_slat);
                prop_assert!(card.x >= -1e-3);
                prop_assert!(card.x + card.width <= vw + 1e-2);
                prop_assert!(card.y >= -1e-3);
                prop_assert!(card.y + card.height <= layout.content_height + 1e-2);
                prop_assert!(card.width > 0.0 && card.height > 0.0);
            }

            // Zero overlap between any two cards.
            for i in 0..layout.cards.len() {
                for j in (i + 1)..layout.cards.len() {
                    prop_assert!(
                        !overview_cards_overlap(&layout.cards[i], &layout.cards[j]),
                        "overview cards must not overlap"
                    );
                }
            }
        })
        .check();
    }

    #[test]
    fn overview_layout_adaptive_column_counts_and_empty() {
        let empty = make_space(&[], 0, 0.0, 0);
        let empty_layout = compute_overview_layout(&empty, 1280.0, 764.0, 16.0);
        assert!(empty_layout.cards.is_empty());
        assert_eq!(empty_layout.cols, 0);
        assert_eq!(empty_layout.rows, 0);
        assert_eq!(empty_layout.content_height, 0.0);

        for (count, expected_cols) in [(1, 1), (2, 2), (4, 2), (5, 3), (9, 3), (10, 4), (18, 4)] {
            let presets = vec![WidthPreset::ThreeQuarter; count];
            let space = make_space(&presets, 0, 0.0, 0);
            let layout = compute_overview_layout(&space, 1232.0, 690.0, 16.0);
            assert_eq!(layout.cols, expected_cols, "count={count}");
            assert_eq!(layout.cards.len(), count);
        }

        // 18 Slats must scroll vertically (content_height > viewport height) with min card height.
        let presets = vec![WidthPreset::ThreeQuarter; 18];
        let space = make_space(&presets, 0, 0.0, 0);
        let layout = compute_overview_layout(&space, 1232.0, 690.0, 16.0);
        assert!(layout.content_height > 690.0);
        assert!(
            layout
                .cards
                .iter()
                .all(|c| c.height >= OVERVIEW_MIN_CARD_HEIGHT - 1e-3)
        );
    }
}
