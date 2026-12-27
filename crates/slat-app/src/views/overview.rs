//! Space Overview mode: zoomed-out floating grid of all Slats in the active Space
//! with live GPU-scaled `NativeSurface` previews and prefix-free jump hints.

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{
    Align, Color, El, Family, ScrollSpec, Shadow, SurfaceFit, Tx, col, el, oklcha, row, text,
};
use slat_core::{Action, SlatId, SlatState, compute_overview_layout};

/// Height of the compact Overview header bar inside the workspace area.
pub const OVERVIEW_HEADER_HEIGHT: f32 = 42.0;
/// Horizontal outer padding around the Overview grid.
pub const OVERVIEW_PAD_X: f32 = 24.0;
/// Vertical outer padding around the Overview grid.
pub const OVERVIEW_PAD_Y: f32 = 16.0;
/// Gap between Overview cards in logical points.
pub const OVERVIEW_GAP: f32 = 16.0;

const CARD_HEADER_HEIGHT: f32 = 30.0;

/// Computes `(grid_viewport_w, grid_viewport_h)` from the workspace dimensions.
pub fn overview_grid_bounds(workspace_w: f32, workspace_h: f32) -> (f32, f32) {
    let grid_vw = (workspace_w - OVERVIEW_PAD_X * 2.0).max(1.0);
    let scroll_h = (workspace_h - OVERVIEW_HEADER_HEIGHT).max(1.0);
    let grid_vh = (scroll_h - OVERVIEW_PAD_Y * 2.0).max(1.0);
    (grid_vw, grid_vh)
}

fn hint_badge(
    label: &str,
    matched_len: usize,
    palette: &ThemePalette,
    hint_style: rune::TextStyle,
    badge_shadow: Shadow,
    active: bool,
) -> El {
    let split = matched_len.min(label.len());
    let (matched, rest) = label.split_at(split);

    let mut badge = row()
        .h(18.0)
        .px(5.0)
        .radius(4.5)
        .continuous_corners()
        .center_y()
        .shrink_by(0.0)
        .fill(if active {
            palette.hint_bg
        } else {
            palette.well
        })
        .border(
            1.0,
            if active {
                palette.hint_fg
            } else {
                palette.border_subtle
            },
        )
        .box_shadow(badge_shadow);

    if !matched.is_empty() {
        badge = badge.child(text(matched).font(hint_style).color(palette.hint_matched));
    }
    if !rest.is_empty() {
        badge = badge.child(text(rest).font(hint_style).color(if active {
            palette.hint_fg
        } else {
            palette.fg_subtle
        }));
    }
    badge
}

fn card_preview_body(
    state: &SlatApp,
    slat: &SlatState,
    host: &str,
    title_text: &str,
    palette: &ThemePalette,
    sid: SlatId,
) -> El {
    let body = el()
        .key(format!("overview-preview-{}", sid.0))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .clip_soft(0.0)
        .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
            app.jump_to_slat_from_overview(sid);
        });

    if slat.crashed {
        let msg_style = palette.text_style(12.0, 500.0, Family::Sans);
        return body.center().fill(palette.well).px(12.0).child(
            el().min_w(0.0).clip_x().child(
                text("Slat renderer crashed — select to reload")
                    .font(msg_style)
                    .color(palette.danger)
                    .truncate(),
            ),
        );
    }

    if let Some(surf) = state.surfaces.get(&sid)
        && surf.revision() > 0
    {
        return body.fill(palette.surface).child(
            el().key(format!("overview-surface-{}", sid.0))
                .w_full()
                .h_full()
                .native_surface(surf, SurfaceFit::Fill)
                .surface_anchor(Align::Start, Align::Start),
        );
    }

    // Styled fallback card for restored/culled Slats without a latched frame yet.
    let title_style = palette.text_style(13.0, 600.0, Family::Sans);
    let host_style = palette.text_style(10.5, 600.0, Family::Mono);
    let url_style = palette.text_style(11.0, 450.0, Family::Mono);
    let fallback_host = if host.is_empty() { "local" } else { host };

    body.fill(palette.well).child(
        col()
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .padding(14.0)
            .gap(6.0)
            .center()
            .child(
                el().max_w(220.0)
                    .px(7.0)
                    .py(2.0)
                    .radius(999.0)
                    .fill(palette.surface)
                    .border(1.0, palette.border_subtle)
                    .clip_x()
                    .child(
                        text(fallback_host.to_string())
                            .font(host_style)
                            .color(palette.fg_muted)
                            .truncate(),
                    ),
            )
            .child(
                el().w_full().min_w(0.0).clip_x().child(
                    text(title_text.to_string())
                        .font(title_style)
                        .color(palette.fg)
                        .truncate(),
                ),
            )
            .child(
                el().w_full().min_w(0.0).clip_x().child(
                    text(slat.url.clone())
                        .font(url_style)
                        .color(palette.fg_subtle)
                        .truncate(),
                ),
            ),
    )
}

pub fn view(state: &SlatApp, palette: &ThemePalette, vw: f32, vh: f32) -> El {
    let space = state.workspace.active_space();
    let (grid_vw, grid_vh) = overview_grid_bounds(vw, vh);
    let layout = compute_overview_layout(space, grid_vw, grid_vh, OVERVIEW_GAP);

    let heading_style = palette.title_style(13.5);
    let meta_style = palette.text_style(11.0, 500.0, Family::Mono);
    let card_title_style = palette.text_style(11.5, 550.0, Family::Sans);
    let card_host_style = palette.text_style(10.5, 500.0, Family::Mono);
    let compact_style = palette.text_style(11.0, 500.0, Family::Sans);

    let typed_prefix = state
        .overview
        .session
        .as_ref()
        .map(|s| s.typed.as_str())
        .unwrap_or("");

    let mut header_left = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .clip_x()
        .child(
            el().min_w(0.0).clip_x().child(
                text(format!("{} — Overview", space.name))
                    .font(heading_style)
                    .color(palette.fg)
                    .truncate(),
            ),
        )
        .child(
            el().px(7.0)
                .py(2.0)
                .radius(999.0)
                .shrink_by(0.0)
                .fill(palette.well)
                .border(1.0, palette.border_subtle)
                .child(
                    text(format!("{} open", space.slats.len()))
                        .font(meta_style)
                        .color(palette.fg_muted),
                ),
        );

    if !typed_prefix.is_empty() {
        header_left = header_left.child(
            el().key("overview-typed-hint")
                .px(7.0)
                .py(2.0)
                .radius(5.0)
                .continuous_corners()
                .shrink_by(0.0)
                .fill(palette.hint_bg)
                .border(1.0, palette.hint_fg)
                .child(
                    text(format!("Hint: {typed_prefix}"))
                        .font(meta_style)
                        .color(palette.hint_fg),
                ),
        );
    }

    let header_right = row()
        .gap(8.0)
        .center_y()
        .shrink_by(0.0)
        .child(
            el().max_w(260.0).clip_x().child(
                text("Type hint · Arrows + Enter · Esc")
                    .font(compact_style)
                    .color(palette.fg_subtle)
                    .truncate(),
            ),
        )
        .child(chrome::close_button(
            "overview-close-btn",
            palette,
            |app: &mut SlatApp, _tx: &mut Tx| {
                app.close_overview();
            },
        ));

    let header = row()
        .key("overview-header")
        .w_full()
        .h(OVERVIEW_HEADER_HEIGHT)
        .shrink_by(0.0)
        .px(OVERVIEW_PAD_X)
        .gap(12.0)
        .center_y()
        .clip_soft(0.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], palette.border_subtle)
        .child(header_left)
        .child(header_right);

    let body = if space.slats.is_empty() {
        let msg_style = palette.text_style(13.0, 500.0, Family::Sans);
        col()
            .key("overview-empty")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
            .gap(10.0)
            .center()
            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                app.close_overview();
            })
            .child(
                text("No open Slats in this Space")
                    .font(msg_style)
                    .color(palette.fg_muted),
            )
            .child(
                el().key("overview-new-slat-btn")
                    .role("button")
                    .px(12.0)
                    .py(6.0)
                    .radius(7.0)
                    .continuous_corners()
                    .fill(palette.accent)
                    .hover_brightness(1.06)
                    .press_brightness(0.94)
                    .press_scale(0.96)
                    .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                        app.close_overview();
                        app.dispatch_action(Action::NewSlat);
                    })
                    .child(
                        text("+ New Slat")
                            .font(compact_style)
                            .color(palette.accent_fg),
                    ),
            )
    } else {
        let canvas_h = layout.content_height.max(grid_vh);
        let mut canvas = el()
            .key("overview-canvas")
            .w(grid_vw)
            .h(canvas_h)
            .shrink_by(0.0)
            .child(
                el().key("overview-backdrop")
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                        app.close_overview();
                    }),
            );

        let hint_style = palette.text_style(10.5, 700.0, Family::Mono);
        let badge_shadow = Shadow {
            x: 0.0,
            y: 1.0,
            blur: 3.0,
            spread: 0.0,
            color: oklcha(0.0, 0.0, 0.0, 0.22),
            inset: false,
        };
        let focused_shadow = palette.slat_shadow(true);
        let unfocused_shadow = palette.slat_shadow(false);

        for (idx, card) in layout.cards.into_iter().enumerate() {
            let Some(slat) = space
                .slats
                .get(idx)
                .filter(|s| s.id == card.slat_id)
                .or_else(|| space.slats.iter().find(|s| s.id == card.slat_id))
            else {
                continue;
            };
            let sid = slat.id;
            let host = chrome::url_host(&slat.url);
            let is_https = slat.url.starts_with("https://");
            let is_devtools = state.devtools_target_for(sid).is_some();
            let title_text = if slat.title.is_empty() {
                slat.url.as_str()
            } else {
                slat.title.as_str()
            };
            let is_selected = idx == state.overview.selected_index;

            let (label, matches_prefix, matched_len) = state
                .overview
                .session
                .as_ref()
                .and_then(|s| s.entry_at(idx, sid))
                .map(|(entry, m, ml)| (entry.label.as_str(), m, ml))
                .unwrap_or(("", true, 0));

            let proto_dot = if is_devtools {
                chrome::status_dot(palette.accent, 5.5)
            } else if is_https {
                chrome::status_dot(
                    if is_selected || card.focused {
                        palette.success
                    } else {
                        palette.fg_subtle
                    },
                    5.5,
                )
            } else {
                chrome::status_dot(palette.warning, 5.5)
            };

            let mut header_left_group = row()
                .grow(1.0)
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .clip_x()
                .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                    app.jump_to_slat_from_overview(sid);
                });

            if !label.is_empty() {
                header_left_group = header_left_group.child(hint_badge(
                    label,
                    matched_len,
                    palette,
                    hint_style,
                    badge_shadow,
                    matches_prefix,
                ));
            }

            header_left_group = header_left_group.child(proto_dot).child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .center_y()
                    .clip_x()
                    .child(
                        text(title_text)
                            .font(card_title_style)
                            .color(if is_selected || card.focused {
                                palette.fg
                            } else {
                                palette.fg_muted
                            })
                            .truncate(),
                    )
                    .children((!host.is_empty()).then(|| {
                        row()
                            .min_w(0.0)
                            .gap(4.0)
                            .center_y()
                            .clip_x()
                            .child(text("·").font(card_title_style).color(palette.fg_subtle))
                            .child(
                                text(host.as_ref())
                                    .font(card_host_style)
                                    .color(palette.fg_subtle)
                                    .truncate(),
                            )
                    })),
            );

            let close_btn = el()
                .key(format!("overview-close-{}", sid.0))
                .role("button")
                .size(20.0, 20.0)
                .radius(5.0)
                .continuous_corners()
                .center()
                .shrink_by(0.0)
                .fill(Color::TRANSPARENT)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
                .press_scale(0.92)
                .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                    app.close_slat_by_id(sid);
                })
                .child(text("×").font(card_title_style).color(palette.fg_subtle));

            let card_header = row()
                .key(format!("overview-card-header-{}", sid.0))
                .w_full()
                .h(CARD_HEADER_HEIGHT)
                .shrink_by(0.0)
                .px(8.0)
                .gap(6.0)
                .center_y()
                .clip_soft(0.0)
                .fill(if is_selected || card.focused {
                    palette.surface
                } else {
                    palette.rail_bg
                })
                .border_sides([0.0, 0.0, 1.0, 0.0], palette.border_subtle)
                .child(header_left_group)
                .child(close_btn);

            let preview = card_preview_body(state, slat, &host, title_text, palette, sid);

            let border_color = if is_selected {
                palette.accent
            } else if card.focused {
                palette.border_focus
            } else {
                palette.border_subtle
            };
            let border_w = if is_selected { 2.0 } else { 1.0 };
            let radius = palette.slat_radius.max(8.0);

            let mut card_el = col()
                .key(format!("overview-card-{}", sid.0))
                .role("button")
                .pin(Some(card.x), Some(card.y), None, None)
                .size(card.width.max(1.0), card.height.max(1.0))
                .continuous_corners()
                .radius(radius)
                .clip_rounded(radius)
                .fill(palette.surface)
                .border(border_w, border_color)
                .box_shadow(if card.focused || is_selected {
                    focused_shadow
                } else {
                    unfocused_shadow
                })
                .child(card_header)
                .child(preview);

            if !matches_prefix {
                card_el = card_el.opacity(0.32);
            }

            canvas = canvas.child(card_el);
        }

        col()
            .key("overview-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
            .px(OVERVIEW_PAD_X)
            .py(OVERVIEW_PAD_Y)
            .scroll(ScrollSpec::default())
            .child(canvas)
    };

    col()
        .key("overview-root")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .clip_soft(0.0)
        .fill(palette.bg)
        .on_layout_tx(|app: &mut SlatApp, [_x, _y, w, h], tx: &mut Tx| {
            app.sync_viewport(w, h, tx.scale());
        })
        .child(header)
        .child(body)
}
