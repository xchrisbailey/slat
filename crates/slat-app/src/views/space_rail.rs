//! Compact top HUD rail (~36 pt) for Spaces, layout mode, Vault status, and InputMode,
//! styled dynamically per `ThemePreset`.

use crate::state::{OmnibarMode, SPACE_RAIL_HEIGHT, SlatApp};
use crate::theme::ThemePalette;
use crate::updater::UpdateState;
use crate::views::chrome;
use crate::views::settings_panel::SettingsTab;
use rune::{Color, El, Family, PointerEvent, Shadow, Tx, col, el, row, text};
use slat_core::{Action, InputMode, LayoutMode, ThemePreset};
use slat_deadbolt::VaultStatus;

pub(crate) fn layout_glyph(mode: LayoutMode, color: Color) -> El {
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

pub(crate) fn overview_glyph(color: Color) -> El {
    col()
        .gap(1.5)
        .shrink_by(0.0)
        .child(
            row()
                .gap(1.5)
                .child(el().size(3.5, 3.5).radius(1.0).fill(color))
                .child(el().size(3.5, 3.5).radius(1.0).fill(color))
                .child(el().size(3.5, 3.5).radius(1.0).fill(color.alpha(0.65))),
        )
        .child(
            row()
                .gap(1.5)
                .child(el().size(3.5, 3.5).radius(1.0).fill(color))
                .child(el().size(3.5, 3.5).radius(1.0).fill(color.alpha(0.65)))
                .child(el().size(3.5, 3.5).radius(1.0).fill(color.alpha(0.45))),
        )
}

pub fn view(state: &SlatApp, palette: &ThemePalette, titlebar_inset: f32, win_w: f32) -> El {
    let label_style = palette.text_style(12.0, 500.0, Family::Sans);
    let compact_style = palette.text_style(11.5, 500.0, Family::Sans);
    let badge_style = palette.text_style(10.5, 600.0, Family::Mono);
    let mode_style = palette.text_style(10.0, 600.0, Family::Mono);

    let preset = palette.preset;
    let segmented_spaces = preset == ThemePreset::MacOsGlass;
    let paper_dots = preset == ThemePreset::PaperStudio;
    let neo_style = preset == ThemePreset::NeoTokyo;

    let mut spaces_inner = row()
        .gap(if segmented_spaces { 2.0 } else { 4.0 })
        .center_y();

    for (idx, space) in state.workspace.spaces.iter().enumerate() {
        let active = space.id == state.workspace.active_space;
        let sid = space.id;
        let badge_num = idx + 1;
        let dot_color = palette.space_dot_color(idx);

        let mut pill = row()
            .key(format!("space-pill-{}", space.id.0))
            .role("button")
            .h(if segmented_spaces { 22.0 } else { 24.0 })
            .px(if segmented_spaces { 9.0 } else { 10.0 })
            .gap(6.0)
            .radius(if paper_dots { 999.0 } else { 7.0 })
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
            if neo_style {
                pill = pill
                    .fill(palette.accent_soft)
                    .border(1.0, palette.border_focus);
                if let Some(glow) = palette.glow_color {
                    pill = pill.box_shadow(Shadow {
                        x: 0.0,
                        y: 0.0,
                        blur: 10.0,
                        spread: 0.0,
                        color: glow,
                        inset: false,
                    });
                }
            } else {
                pill = pill
                    .fill(palette.surface)
                    .border(1.0, palette.border_subtle)
                    .box_shadow(palette.segment_shadow());
            }

            if neo_style {
                pill = pill.child(
                    text(format!("{badge_num:02}"))
                        .font(badge_style)
                        .color(palette.accent),
                );
            } else {
                pill = pill.child(chrome::status_dot(dot_color, 5.5));
            }
        } else {
            pill = pill
                .fill(Color::TRANSPARENT)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press);
            if paper_dots {
                pill = pill.child(chrome::status_dot(dot_color.alpha(0.75), 5.5));
            } else if neo_style {
                pill = pill.child(
                    text(format!("{badge_num:02}"))
                        .font(badge_style)
                        .color(palette.fg_subtle),
                );
            } else if !segmented_spaces {
                pill = pill.child(
                    text(format!("{badge_num}"))
                        .font(badge_style)
                        .color(palette.fg_subtle),
                );
            }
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

        if !segmented_spaces {
            pill = pill.child(
                text(format!("{}", space.slats.len()))
                    .font(badge_style)
                    .color(if active {
                        palette.fg_muted
                    } else {
                        palette.fg_subtle
                    }),
            );
        }
        spaces_inner = spaces_inner.child(pill);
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

    let mut spaces_row = row()
        .key("space-pills")
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .center_y()
        .clip_soft(0.0);

    if segmented_spaces {
        spaces_row = spaces_row.child(
            spaces_inner
                .padding(2.0)
                .radius(8.0)
                .continuous_corners()
                .fill(palette.well)
                .border(1.0, palette.border_subtle),
        );
    } else {
        spaces_row = spaces_row.child(spaces_inner);
    }
    spaces_row = spaces_row.child(add_space_btn).child(manage_spaces_btn);

    // Optional centered URL/Search trigger pill on wider viewports for MacOsGlass & NeoTokyo.
    let show_center_pill =
        win_w >= 1040.0 && matches!(preset, ThemePreset::MacOsGlass | ThemePreset::NeoTokyo);
    let center_trigger = show_center_pill.then(|| {
        let focused_host = state
            .workspace
            .active_space()
            .focused()
            .and_then(|s| {
                url::Url::parse(&s.url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
            })
            .filter(|h| !h.is_empty());

        let (prompt_text, shortcut_hint) = if neo_style {
            ("Search or jump…".to_string(), "⌘K")
        } else {
            (
                focused_host.unwrap_or_else(|| "Search or enter address".to_string()),
                "⌘L",
            )
        };

        row()
            .key("rail-search-trigger")
            .role("button")
            .w(210.0)
            .h(24.0)
            .px(10.0)
            .gap(6.0)
            .radius(999.0)
            .center_y()
            .shrink_by(0.0)
            .fill(if neo_style {
                palette.well
            } else {
                palette.surface.alpha(0.86)
            })
            .border(1.0, palette.border_subtle)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press)
            .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                app.open_omnibar(
                    if neo_style {
                        OmnibarMode::SpaceSwitcher
                    } else {
                        OmnibarMode::NavigateCurrent
                    },
                    "",
                );
            })
            .child(
                text(prompt_text)
                    .font(compact_style)
                    .color(palette.fg_muted)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                text(shortcut_hint)
                    .font(badge_style)
                    .color(palette.fg_subtle),
            )
    });

    let layout_mode = state.workspace.active_space().layout_mode;
    let layout_label = match layout_mode {
        LayoutMode::Strip => "Strip",
        LayoutMode::Tile => "Tile",
    };

    let layout_pill = if paper_dots {
        // Tactile Strip | Tile rocker pill for Paper Studio.
        row()
            .key("layout-mode-pill")
            .role("button")
            .h(24.0)
            .padding(2.0)
            .gap(2.0)
            .radius(999.0)
            .center_y()
            .shrink_by(0.0)
            .fill(palette.well)
            .border(1.0, palette.border_subtle)
            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                app.dispatch_action(Action::ToggleLayoutMode);
            })
            .child(
                el().h(20.0)
                    .px(7.0)
                    .radius(999.0)
                    .center()
                    .fill(if layout_mode == LayoutMode::Strip {
                        palette.surface
                    } else {
                        Color::TRANSPARENT
                    })
                    .child(text("Strip").font(compact_style).color(
                        if layout_mode == LayoutMode::Strip {
                            palette.fg
                        } else {
                            palette.fg_muted
                        },
                    )),
            )
            .child(
                el().h(20.0)
                    .px(7.0)
                    .radius(999.0)
                    .center()
                    .fill(if layout_mode == LayoutMode::Tile {
                        palette.surface
                    } else {
                        Color::TRANSPARENT
                    })
                    .child(text("Tile").font(compact_style).color(
                        if layout_mode == LayoutMode::Tile {
                            palette.fg
                        } else {
                            palette.fg_muted
                        },
                    )),
            )
    } else {
        row()
            .key("layout-mode-pill")
            .role("button")
            .h(24.0)
            .px(8.0)
            .gap(5.0)
            .radius(7.0)
            .continuous_corners()
            .center_y()
            .shrink_by(0.0)
            .fill(if neo_style || segmented_spaces {
                palette.well
            } else {
                Color::TRANSPARENT
            })
            .border(
                if neo_style || segmented_spaces {
                    1.0
                } else {
                    0.0
                },
                palette.border_subtle,
            )
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press)
            .press_scale(0.96)
            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                app.dispatch_action(Action::ToggleLayoutMode);
            })
            .child(layout_glyph(
                layout_mode,
                if neo_style {
                    palette.accent
                } else {
                    palette.fg_muted
                },
            ))
            .child(text(layout_label).font(compact_style).color(palette.fg))
    };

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
        .child(overview_glyph(if state.overview.open {
            palette.fg
        } else {
            palette.fg_muted
        }));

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
        .radius(if paper_dots { 999.0 } else { 7.0 })
        .continuous_corners()
        .center_y()
        .shrink_by(0.0)
        .fill(if paper_dots {
            palette.surface
        } else {
            Color::TRANSPARENT
        })
        .border(if paper_dots { 1.0 } else { 0.0 }, palette.border_subtle)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.96)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.dispatch_action(Action::OpenDeadboltPicker);
        })
        .child(chrome::status_dot(vault_color, 6.0))
        .child(text(vault_text).font(compact_style).color(palette.fg_muted));

    let (mode_bg, mode_color) = match state.input_mode {
        InputMode::Normal => (palette.mode_normal_bg, palette.mode_normal_fg),
        InputMode::PassThrough => (palette.warning_soft, palette.warning),
        InputMode::Hint => (palette.accent_soft, palette.accent),
        InputMode::Overview => (palette.accent_soft, palette.accent),
        InputMode::WebInput => (palette.pill_bg, palette.success),
        _ => (palette.pill_bg, palette.pill_fg),
    };
    let mode_text_font = if palette.friendly_labels {
        compact_style
    } else {
        mode_style
    };
    let mode_pill = el()
        .key("input-mode-pill")
        .h(22.0)
        .px(if palette.friendly_labels { 9.0 } else { 7.0 })
        .radius(999.0)
        .center()
        .shrink_by(0.0)
        .fill(mode_bg)
        .child(
            text(chrome::mode_label(state.input_mode, palette))
                .font(mode_text_font)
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
                .max_w(if show_center_pill { 150.0 } else { 220.0 })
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

    let space_blocked: u64 = state
        .workspace
        .active_space()
        .slats
        .iter()
        .map(|s| u64::from(s.blocked_count))
        .sum();
    if space_blocked > 0
        && win_w >= 860.0
        && matches!(
            preset,
            ThemePreset::NeoTokyo | ThemePreset::PaperStudio | ThemePreset::MacOsGlass
        )
    {
        right_pills = right_pills.child(
            row()
                .key("rail-shield-pill")
                .h(22.0)
                .px(7.0)
                .gap(4.0)
                .radius(999.0)
                .center_y()
                .shrink_by(0.0)
                .fill(palette.pill_bg)
                .child(chrome::status_dot(palette.success, 5.5))
                .child(
                    text(format!("{space_blocked} blocked"))
                        .font(badge_style)
                        .color(palette.pill_fg),
                ),
        );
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

    let mut rail = row()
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
        .children(center_trigger)
        .child(right_pills);

    if let Some(material) = palette.shell_material {
        rail = rail.system_material(material);
    }
    rail
}
