//! Compact top HUD rail (~36 pt) for Spaces, layout mode, Vault status, and InputMode.

use crate::state::{SPACE_RAIL_HEIGHT, SlatApp};
use crate::theme::ThemePalette;
use crate::updater::UpdateState;
use crate::views::chrome;
use crate::views::settings_panel::SettingsTab;
use rune::{Color, El, Family, PointerEvent, Tx, col, el, row, text};
use slat_core::{Action, InputMode, LayoutMode};
use slat_deadbolt::VaultStatus;

fn layout_glyph(mode: LayoutMode, color: Color) -> El {
    match mode {
        LayoutMode::Strip => row()
            .gap(2.0)
            .center_y()
            .shrink_by(0.0)
            .child(el().size(4.5, 10.0).radius(1.5).fill(color))
            .child(el().size(4.5, 10.0).radius(1.5).fill(color.alpha(0.55))),
        LayoutMode::Tile => col()
            .gap(1.5)
            .shrink_by(0.0)
            .child(
                row()
                    .gap(1.5)
                    .child(el().size(4.5, 4.5).radius(1.0).fill(color))
                    .child(el().size(4.5, 4.5).radius(1.0).fill(color)),
            )
            .child(
                row()
                    .gap(1.5)
                    .child(el().size(4.5, 4.5).radius(1.0).fill(color))
                    .child(el().size(4.5, 4.5).radius(1.0).fill(color.alpha(0.65))),
            ),
    }
}

pub fn view(state: &SlatApp, palette: &ThemePalette, titlebar_inset: f32) -> El {
    let label_style = palette.text_style(12.0, 500.0, Family::Sans);
    let compact_style = palette.text_style(11.5, 500.0, Family::Sans);
    let badge_style = palette.text_style(10.5, 600.0, Family::Mono);
    let mode_style = palette.text_style(10.0, 600.0, Family::Mono);

    let mut spaces_row = row()
        .key("space-pills")
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .center_y()
        .clip_soft(0.0);

    for (idx, space) in state.workspace.spaces.iter().enumerate() {
        let active = space.id == state.workspace.active_space;
        let sid = space.id;
        let badge_num = idx + 1;

        let mut pill = row()
            .key(format!("space-pill-{}", space.id.0))
            .role("button")
            .h(24.0)
            .px(10.0)
            .gap(6.0)
            .radius(7.0)
            .continuous_corners()
            .center_y()
            .shrink_by(0.0)
            .press_scale(0.97)
            .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                app.switch_space_id(sid);
            })
            .on_secondary_press_local(move |app: &mut SlatApp, _ev: PointerEvent, _tx: &mut Tx| {
                app.open_space_manager(Some(sid));
            });

        if active {
            pill = pill
                .fill(palette.surface)
                .border(1.0, palette.border_subtle)
                .box_shadow(palette.segment_shadow())
                .child(chrome::status_dot(palette.accent, 5.5));
        } else {
            pill = pill
                .fill(Color::TRANSPARENT)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
                .child(
                    text(format!("{badge_num}"))
                        .font(badge_style)
                        .color(palette.fg_subtle),
                );
        }

        pill = pill.child(text(space.name.clone()).font(label_style).color(if active {
            palette.fg
        } else {
            palette.fg_muted
        }));

        if let Some(cid) = space.container.badge_label() {
            pill = pill.child(
                el().px(5.0)
                    .py(1.0)
                    .radius(999.0)
                    .fill(if active {
                        palette.accent_soft
                    } else {
                        palette.well
                    })
                    .child(text(cid).font(mode_style).color(if active {
                        palette.pill_fg
                    } else {
                        palette.fg_subtle
                    })),
            );
        }

        let pill = pill.child(
            text(format!("{}", space.slats.len()))
                .font(badge_style)
                .color(if active {
                    palette.fg_muted
                } else {
                    palette.fg_subtle
                }),
        );
        spaces_row = spaces_row.child(pill);
    }

    let add_space_btn = el()
        .key("space-new-btn")
        .role("button")
        .size(24.0, 24.0)
        .radius(7.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.94)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.open_new_space_modal();
        })
        .child(text("+").font(label_style).color(palette.fg_muted));

    let manage_spaces_btn = el()
        .key("space-manage-btn")
        .role("button")
        .h(24.0)
        .px(7.0)
        .radius(7.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(if state.space_manager.open {
            palette.surface_active
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.94)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.open_space_manager(None);
        })
        .child(
            text("···")
                .font(compact_style)
                .color(if state.space_manager.open {
                    palette.fg
                } else {
                    palette.fg_muted
                }),
        );

    spaces_row = spaces_row.child(add_space_btn).child(manage_spaces_btn);

    let layout_mode = state.workspace.active_space().layout_mode;
    let layout_label = match layout_mode {
        LayoutMode::Strip => "Strip",
        LayoutMode::Tile => "Tile",
    };
    let layout_pill = row()
        .key("layout-mode-pill")
        .role("button")
        .h(24.0)
        .px(8.0)
        .gap(5.0)
        .radius(7.0)
        .continuous_corners()
        .center_y()
        .shrink_by(0.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.96)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.dispatch_action(Action::ToggleLayoutMode);
        })
        .child(layout_glyph(layout_mode, palette.fg_muted))
        .child(text(layout_label).font(compact_style).color(palette.fg));

    let overview_glyph_color = if state.overview.open {
        palette.fg
    } else {
        palette.fg_muted
    };
    let overview_glyph = col()
        .gap(1.5)
        .shrink_by(0.0)
        .child(
            row()
                .gap(1.5)
                .child(el().size(3.5, 3.5).radius(1.0).fill(overview_glyph_color))
                .child(el().size(3.5, 3.5).radius(1.0).fill(overview_glyph_color))
                .child(
                    el().size(3.5, 3.5)
                        .radius(1.0)
                        .fill(overview_glyph_color.alpha(0.65)),
                ),
        )
        .child(
            row()
                .gap(1.5)
                .child(el().size(3.5, 3.5).radius(1.0).fill(overview_glyph_color))
                .child(
                    el().size(3.5, 3.5)
                        .radius(1.0)
                        .fill(overview_glyph_color.alpha(0.65)),
                )
                .child(
                    el().size(3.5, 3.5)
                        .radius(1.0)
                        .fill(overview_glyph_color.alpha(0.45)),
                ),
        );
    let overview_pill = row()
        .key("overview-pill")
        .role("button")
        .h(24.0)
        .px(7.0)
        .gap(5.0)
        .radius(7.0)
        .continuous_corners()
        .center_y()
        .shrink_by(0.0)
        .fill(if state.overview.open {
            palette.surface_active
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.96)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.toggle_overview();
        })
        .child(overview_glyph);

    let (vault_text, vault_color) = match &state.vault_status {
        VaultStatus::Ready => ("Vault", palette.success),
        VaultStatus::Locked { touch_id_ready } => {
            if *touch_id_ready {
                ("Touch ID", palette.warning)
            } else {
                ("Locked", palette.warning)
            }
        }
        VaultStatus::NotRunning => ("Offline", palette.fg_subtle),
        VaultStatus::ProtocolMismatch { .. } => ("Mismatch", palette.danger),
    };
    let vault_pill = row()
        .key("vault-status-pill")
        .role("button")
        .h(24.0)
        .px(8.0)
        .gap(5.0)
        .radius(7.0)
        .continuous_corners()
        .center_y()
        .shrink_by(0.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.96)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.dispatch_action(Action::OpenDeadboltPicker);
        })
        .child(chrome::status_dot(vault_color, 6.0))
        .child(text(vault_text).font(compact_style).color(palette.fg_muted));

    let (mode_bg, mode_color) = match state.input_mode {
        InputMode::Normal => (Color::TRANSPARENT, palette.fg_subtle),
        InputMode::PassThrough => (palette.warning_soft, palette.warning),
        InputMode::Hint => (palette.accent_soft, palette.accent),
        InputMode::Overview => (palette.accent_soft, palette.accent),
        InputMode::WebInput => (palette.pill_bg, palette.success),
        _ => (palette.pill_bg, palette.pill_fg),
    };
    let mode_pill = el()
        .key("input-mode-pill")
        .h(22.0)
        .px(7.0)
        .radius(999.0)
        .center()
        .shrink_by(0.0)
        .fill(mode_bg)
        .child(
            text(state.input_mode.label())
                .font(mode_style)
                .color(mode_color),
        );

    let settings_pill = el()
        .key("settings-pill")
        .role("button")
        .h(24.0)
        .px(8.0)
        .radius(7.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(if state.settings.open {
            palette.surface_active
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.96)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.toggle_settings();
        })
        .child(
            text("Settings")
                .font(compact_style)
                .color(if state.settings.open {
                    palette.fg
                } else {
                    palette.fg_muted
                }),
        );

    let help_pill = el()
        .key("help-pill")
        .role("button")
        .h(24.0)
        .min_w(24.0)
        .px(7.0)
        .radius(7.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(if state.help_open {
            palette.surface_active
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.96)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.toggle_help();
        })
        .child(text("?").font(compact_style).color(if state.help_open {
            palette.fg
        } else {
            palette.fg_muted
        }));

    let mut right_pills = row().gap(4.0).center_y().shrink_by(0.0);
    if let Some(ref notice) = state.status_notice {
        right_pills = right_pills.child(
            el().key("status-notice")
                .max_w(220.0)
                .px(6.0)
                .clip_x()
                .child(
                    text(notice.clone())
                        .font(compact_style)
                        .color(palette.fg_muted)
                        .truncate(),
                ),
        );
    }
    let show_downloads =
        !state.downloads.is_empty() || !state.download_history.is_empty() || state.downloads_open;
    if show_downloads {
        let active_dl = state.downloads.iter().any(|d| !d.done);
        let downloads_pill = row()
            .key("downloads-pill")
            .role("button")
            .h(24.0)
            .px(8.0)
            .gap(5.0)
            .radius(7.0)
            .continuous_corners()
            .center_y()
            .shrink_by(0.0)
            .fill(if state.downloads_open {
                palette.surface_active
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press)
            .press_scale(0.96)
            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                app.toggle_downloads_panel();
            })
            .children(active_dl.then(|| chrome::status_dot(palette.accent, 6.0)))
            .child(text("Downloads").font(compact_style).color(
                if state.downloads_open || active_dl {
                    palette.fg
                } else {
                    palette.fg_muted
                },
            ));
        right_pills = right_pills.child(downloads_pill);
    }

    let update_label = match &state.update_state {
        UpdateState::Available(r) => Some((format!("↑ v{}", r.version), true)),
        UpdateState::Downloading {
            progress_pct: Some(pct),
            ..
        } => Some((format!("Updating {pct}%"), false)),
        UpdateState::Downloading {
            progress_pct: None, ..
        } => Some(("Updating…".to_string(), false)),
        UpdateState::Verifying { .. } => Some(("Verifying…".to_string(), false)),
        UpdateState::Installing { .. } => Some(("Restarting…".to_string(), false)),
        UpdateState::Idle
        | UpdateState::Checking
        | UpdateState::UpToDate { .. }
        | UpdateState::Error(_) => None,
    };
    if let Some((label, is_available)) = update_label {
        let mut update_pill = row()
            .key("update-pill")
            .role("button")
            .h(24.0)
            .px(8.0)
            .gap(5.0)
            .radius(7.0)
            .continuous_corners()
            .center_y()
            .shrink_by(0.0)
            .press_scale(0.96)
            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                app.open_settings_tab(SettingsTab::General);
            });
        if is_available {
            update_pill = update_pill
                .fill(palette.accent_soft)
                .border(1.0, palette.border_focus)
                .hover_brightness(1.05)
                .press_brightness(0.95);
        } else {
            update_pill = update_pill
                .fill(palette.surface)
                .border(1.0, palette.border_subtle);
        }
        update_pill = update_pill
            .child(chrome::status_dot(palette.accent, 6.0))
            .child(text(label).font(compact_style).color(if is_available {
                palette.accent
            } else {
                palette.fg_muted
            }));
        right_pills = right_pills.child(update_pill);
    }

    right_pills = right_pills
        .child(layout_pill)
        .child(overview_pill)
        .child(vault_pill)
        .child(mode_pill)
        .child(chrome::hairline_v(palette, 14.0))
        .child(settings_pill)
        .child(help_pill);

    let left_pad = if titlebar_inset > 0.0 {
        titlebar_inset + 14.0
    } else {
        12.0
    };

    row()
        .key("space-rail")
        .w_full()
        .h(SPACE_RAIL_HEIGHT)
        .shrink_by(0.0)
        .pl(left_pad)
        .pr(12.0)
        .gap(8.0)
        .center_y()
        .window_drag()
        .fill(palette.rail_bg)
        .border_sides([0.0, 0.0, 1.0, 0.0], palette.border_subtle)
        .clip_soft(0.0)
        .child(spaces_row)
        .child(right_pills)
}
