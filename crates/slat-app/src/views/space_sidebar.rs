//! Collapsible Left Space Sidebar (`RailPosition::Left`) with Space switcher pills,
//! vertical Slat list with live viewport bracket, and bottom-pinned Vault/Shield/Settings controls.

use crate::state::{OmnibarMode, SIDEBAR_WIDTH_COLLAPSED, SIDEBAR_WIDTH_EXPANDED, SlatApp};
use crate::theme::ThemePalette;
use crate::updater::UpdateState;
use crate::views::chrome;
use crate::views::settings_panel::SettingsTab;
use crate::views::space_rail::{layout_glyph, overview_glyph};
use rune::{Color, El, Family, HelpKey, PointerEvent, ScrollSpec, Tx, col, el, row, text};
use slat_core::{Action, InputMode, LayoutMode, SlatRect};
use slat_deadbolt::VaultStatus;

fn slat_monogram(title: &str, host: &str) -> char {
    let source = if !title.trim().is_empty() {
        title.trim()
    } else if !host.is_empty() {
        host
    } else {
        "S"
    };
    source
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or('S')
}

pub fn view(
    state: &SlatApp,
    palette: &ThemePalette,
    titlebar_inset: f32,
    collapsed: bool,
    rects: &[SlatRect],
) -> El {
    if collapsed {
        return collapsed_view(state, palette, titlebar_inset);
    }

    let label_style = palette.text_style(12.0, 520.0, Family::Sans);
    let compact_style = palette.text_style(11.0, 500.0, Family::Sans);
    let badge_style = palette.text_style(10.0, 600.0, Family::Mono);
    let section_style = palette.text_style(10.0, 600.0, Family::Sans);

    // Top header band reserving space for macOS traffic lights when present.
    let top_left_pad = if titlebar_inset > 0.0 {
        titlebar_inset + 8.0
    } else {
        10.0
    };
    let search_btn = el()
        .key("sidebar-omnibar-btn")
        .role("button")
        .h(24.0)
        .px(7.0)
        .radius(6.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.95)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.open_omnibar(OmnibarMode::SpaceSwitcher, "");
        })
        .child(text("⌘K").font(badge_style).color(palette.fg_muted));

    let collapse_btn = el()
        .key("sidebar-collapse-btn")
        .role("button")
        .size(24.0, 24.0)
        .radius(6.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.94)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.toggle_sidebar_collapsed();
        })
        .child(text("‹").font(label_style).color(palette.fg_muted));

    let header_bar = row()
        .key("sidebar-header")
        .w_full()
        .h(36.0)
        .pl(top_left_pad)
        .pr(10.0)
        .gap(4.0)
        .center_y()
        .shrink_by(0.0)
        .window_drag()
        .child(el().grow(1.0).min_w(0.0))
        .child(search_btn)
        .child(collapse_btn);

    // Space switcher pills.
    let mut spaces_list = col().key("space-pills").w_full().min_w(0.0).gap(3.0);
    for (idx, space) in state.workspace.spaces.iter().enumerate() {
        let active = space.id == state.workspace.active_space;
        let sid = space.id;
        let dot_color = palette.space_dot_color(idx);
        let mut pill = row()
            .key(format!("space-pill-{}", space.id.0))
            .role("button")
            .w_full()
            .min_w(0.0)
            .h(27.0)
            .px(8.0)
            .gap(7.0)
            .radius(8.0)
            .continuous_corners()
            .center_y()
            .clip_x()
            .press_scale(0.98)
            .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                app.switch_space_id(sid);
            })
            .on_secondary_press_local(move |app: &mut SlatApp, _ev: PointerEvent, _tx: &mut Tx| {
                app.open_space_manager(Some(sid));
            });

        if active {
            pill = pill
                .fill(palette.surface_active)
                .border(1.0, palette.border_subtle)
                .box_shadow(palette.segment_shadow());
        } else {
            pill = pill
                .fill(Color::TRANSPARENT)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press);
        }

        pill = pill
            .child(chrome::status_dot(
                if active {
                    dot_color
                } else {
                    dot_color.alpha(0.55)
                },
                6.0,
            ))
            .child(
                text(space.name.clone())
                    .font(label_style)
                    .color(if active { palette.fg } else { palette.fg_muted })
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );

        if let Some(cid) = space.container.badge_label() {
            pill = pill.child(
                el().px(4.5)
                    .py(1.0)
                    .radius(999.0)
                    .shrink_by(0.0)
                    .fill(palette.well)
                    .child(text(cid).font(badge_style).color(palette.fg_subtle)),
            );
        }

        pill = pill.child(
            text(format!("{}", space.slats.len()))
                .font(badge_style)
                .color(if active {
                    palette.fg_muted
                } else {
                    palette.fg_subtle
                }),
        );
        spaces_list = spaces_list.child(pill);
    }

    let spaces_header = row()
        .w_full()
        .min_w(0.0)
        .px(4.0)
        .center_y()
        .justify_between()
        .child(
            text("SPACES")
                .font(section_style)
                .color(palette.fg_subtle)
                .truncate(),
        )
        .child(
            row()
                .gap(2.0)
                .shrink_by(0.0)
                .child(
                    el().key("space-new-btn")
                        .role("button")
                        .size(22.0, 22.0)
                        .radius(6.0)
                        .continuous_corners()
                        .center()
                        .fill(Color::TRANSPARENT)
                        .hover_fill(palette.surface_hover)
                        .press_fill(palette.surface_press)
                        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                            app.open_new_space_modal();
                        })
                        .child(text("+").font(label_style).color(palette.fg_muted)),
                )
                .child(
                    el().key("space-manage-btn")
                        .role("button")
                        .h(22.0)
                        .px(5.0)
                        .radius(6.0)
                        .continuous_corners()
                        .center()
                        .fill(if state.space_manager.open {
                            palette.surface_active
                        } else {
                            Color::TRANSPARENT
                        })
                        .hover_fill(palette.surface_hover)
                        .press_fill(palette.surface_press)
                        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                            app.open_space_manager(None);
                        })
                        .child(text("···").font(compact_style).color(palette.fg_muted)),
                ),
        );

    // Active Space Slats list with live viewport bracket indicator.
    let active_space = state.workspace.active_space();
    let mode_header_label = match active_space.layout_mode {
        LayoutMode::Strip => "IN STRIP",
        LayoutMode::Tile => "IN TILE",
    };

    let slats_header = row()
        .w_full()
        .min_w(0.0)
        .px(4.0)
        .center_y()
        .justify_between()
        .child(
            text(mode_header_label)
                .font(section_style)
                .color(palette.fg_subtle)
                .truncate(),
        )
        .child(
            el().key("sidebar-new-slat-btn")
                .role("button")
                .size(22.0, 22.0)
                .radius(6.0)
                .continuous_corners()
                .center()
                .fill(Color::TRANSPARENT)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.dispatch_action(Action::NewSlat);
                })
                .child(text("+").font(label_style).color(palette.fg_muted)),
        );

    let mut slats_scroll = col()
        .key("sidebar-slats-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .gap(3.0)
        .scroll(ScrollSpec::default());

    for (idx, slat) in active_space.slats.iter().enumerate() {
        let sid = slat.id;
        let focused = active_space.focused_slat == Some(sid);
        let in_view = rects
            .get(idx)
            .filter(|r| r.slat_id == sid)
            .map(|r| r.visible)
            .unwrap_or_else(|| rects.iter().any(|r| r.slat_id == sid && r.visible));
        let host = chrome::url_host(&slat.url);
        let title = if slat.title.is_empty() {
            if host.is_empty() {
                slat.url.as_str()
            } else {
                host.as_ref()
            }
        } else {
            slat.title.as_str()
        };
        let mut mono_buf = [0u8; 4];
        let mono_str = slat_monogram(&slat.title, &host).encode_utf8(&mut mono_buf);
        let badge_tint = palette.space_dot_color(idx);

        let bracket = el()
            .w(2.5)
            .h(22.0)
            .radius(999.0)
            .shrink_by(0.0)
            .fill(if focused {
                palette.accent
            } else if in_view {
                palette.fg_subtle.alpha(0.55)
            } else {
                Color::TRANSPARENT
            });

        let icon_chip = el()
            .size(20.0, 20.0)
            .radius(6.0)
            .continuous_corners()
            .center()
            .shrink_by(0.0)
            .fill(if focused { badge_tint } else { palette.well })
            .child(text(&*mono_str).font(badge_style).color(if focused {
                palette.accent_fg
            } else {
                palette.fg_muted
            }));

        let mut text_col = col().grow(1.0).min_w(0.0).gap(1.0).clip_x().child(
            text(title)
                .font(compact_style)
                .color(if focused {
                    palette.fg
                } else if in_view {
                    palette.fg_muted
                } else {
                    palette.fg_subtle
                })
                .truncate(),
        );
        if !host.is_empty() {
            text_col = text_col.child(
                text(host.as_ref())
                    .font(badge_style)
                    .color(palette.fg_subtle)
                    .truncate(),
            );
        }

        let mut item = row()
            .key(format!("sidebar-slat-{}", sid.0))
            .role("button")
            .w_full()
            .min_w(0.0)
            .px(6.0)
            .py(5.0)
            .gap(6.0)
            .radius(9.0)
            .continuous_corners()
            .center_y()
            .clip_x()
            .press_scale(0.98)
            .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                app.focus_slat(sid);
            });

        if focused {
            item = item
                .fill(palette.surface_active)
                .border(1.0, palette.border_subtle);
        } else if in_view {
            item = item
                .fill(palette.surface_hover.alpha(0.65))
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press);
        } else {
            item = item
                .fill(Color::TRANSPARENT)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press);
        }

        item = item.child(bracket).child(icon_chip).child(text_col);

        if focused {
            item = item.child(
                el().key(format!("sidebar-slat-close-{}", sid.0))
                    .role("button")
                    .size(18.0, 18.0)
                    .radius(5.0)
                    .center()
                    .shrink_by(0.0)
                    .fill(Color::TRANSPARENT)
                    .hover_fill(palette.surface_press)
                    .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                        app.close_slat_by_id(sid);
                    })
                    .child(text("×").font(compact_style).color(palette.fg_muted)),
            );
        }

        slats_scroll = slats_scroll.child(item);
    }

    // Bottom pinned status & controls cluster.
    let total_blocked: u64 = active_space
        .slats
        .iter()
        .map(|s| u64::from(s.blocked_count))
        .sum();
    let shield_text = if total_blocked > 0 {
        format!("{total_blocked} blocked")
    } else {
        "Shield On".to_string()
    };

    let layout_mode = active_space.layout_mode;
    let layout_label = match layout_mode {
        LayoutMode::Strip => "Strip",
        LayoutMode::Tile => "Tile",
    };

    let layout_btn = row()
        .key("layout-mode-pill")
        .role("button")
        .h(24.0)
        .px(7.0)
        .gap(5.0)
        .radius(6.0)
        .continuous_corners()
        .center_y()
        .shrink_by(0.0)
        .fill(palette.well)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.dispatch_action(Action::ToggleLayoutMode);
        })
        .child(layout_glyph(layout_mode, palette.fg_muted))
        .child(text(layout_label).font(compact_style).color(palette.fg));

    let overview_btn = row()
        .key("overview-pill")
        .role("button")
        .h(24.0)
        .px(6.0)
        .radius(6.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(if state.overview.open {
            palette.surface_active
        } else {
            palette.well
        })
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.toggle_overview();
        })
        .child(overview_glyph(if state.overview.open {
            palette.fg
        } else {
            palette.fg_muted
        }));

    let shield_row = row()
        .w_full()
        .min_w(0.0)
        .px(8.0)
        .py(5.0)
        .gap(6.0)
        .radius(8.0)
        .continuous_corners()
        .center_y()
        .fill(palette.card_bg)
        .border(1.0, palette.border_subtle)
        .child(chrome::status_dot(palette.success, 6.0))
        .child(
            text(shield_text)
                .font(compact_style)
                .color(palette.fg_muted)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(layout_btn)
        .child(overview_btn);

    let (vault_text, vault_color) = match &state.vault_status {
        VaultStatus::Ready => ("Vault Ready", palette.success),
        VaultStatus::Locked { touch_id_ready } => {
            if *touch_id_ready {
                ("Touch ID", palette.warning)
            } else {
                ("Vault Locked", palette.warning)
            }
        }
        VaultStatus::NotRunning => ("Vault Offline", palette.fg_subtle),
        VaultStatus::ProtocolMismatch { .. } => ("Vault Mismatch", palette.danger),
    };

    let (mode_bg, mode_color) = match state.input_mode {
        InputMode::Normal => (palette.mode_normal_bg, palette.mode_normal_fg),
        InputMode::PassThrough => (palette.warning_soft, palette.warning),
        InputMode::Hint | InputMode::Overview => (palette.accent_soft, palette.accent),
        InputMode::WebInput => (palette.pill_bg, palette.success),
        _ => (palette.pill_bg, palette.pill_fg),
    };

    let vault_row = row()
        .key("vault-status-pill")
        .role("button")
        .w_full()
        .min_w(0.0)
        .px(8.0)
        .py(5.0)
        .gap(6.0)
        .radius(8.0)
        .continuous_corners()
        .center_y()
        .fill(palette.card_bg)
        .border(1.0, palette.border_subtle)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.dispatch_action(Action::OpenDeadboltPicker);
        })
        .child(chrome::status_dot(vault_color, 6.0))
        .child(
            text(vault_text)
                .font(compact_style)
                .color(palette.fg_muted)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            el().key("input-mode-pill")
                .px(6.0)
                .py(2.0)
                .radius(999.0)
                .shrink_by(0.0)
                .fill(mode_bg)
                .child(
                    text(chrome::mode_label(state.input_mode, palette))
                        .font(badge_style)
                        .color(mode_color),
                ),
        );

    let mut utility_row = row()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .center_y()
        .child(
            el().key("settings-pill")
                .role("button")
                .grow(1.0)
                .min_w(0.0)
                .h(24.0)
                .px(8.0)
                .radius(7.0)
                .continuous_corners()
                .center()
                .fill(if state.settings.open {
                    palette.surface_active
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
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
                        })
                        .truncate(),
                ),
        )
        .child(
            el().key("help-pill")
                .role("button")
                .size(24.0, 24.0)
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
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.toggle_help();
                })
                .child(text("?").font(compact_style).color(if state.help_open {
                    palette.fg
                } else {
                    palette.fg_muted
                })),
        );

    let show_downloads =
        !state.downloads.is_empty() || !state.download_history.is_empty() || state.downloads_open;
    if show_downloads {
        utility_row = utility_row.child(
            el().key("downloads-pill")
                .role("button")
                .h(24.0)
                .px(7.0)
                .radius(7.0)
                .continuous_corners()
                .center()
                .shrink_by(0.0)
                .fill(if state.downloads_open {
                    palette.surface_active
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.toggle_downloads_panel();
                })
                .child(text("DL").font(badge_style).color(palette.fg_muted)),
        );
    }

    let mut footer = col()
        .w_full()
        .min_w(0.0)
        .gap(5.0)
        .shrink_by(0.0)
        .child(chrome::hairline_h(palette));

    if let Some(ref notice) = state.status_notice {
        footer = footer.child(
            el().key("status-notice")
                .w_full()
                .min_w(0.0)
                .px(4.0)
                .clip_x()
                .child(
                    text(notice.clone())
                        .font(compact_style)
                        .color(palette.fg_muted)
                        .truncate(),
                ),
        );
    }

    if let UpdateState::Available(ref rel) = state.update_state {
        footer = footer.child(
            row()
                .key("update-pill")
                .role("button")
                .w_full()
                .min_w(0.0)
                .h(24.0)
                .px(8.0)
                .gap(5.0)
                .radius(7.0)
                .continuous_corners()
                .center_y()
                .fill(palette.accent_soft)
                .border(1.0, palette.border_focus)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.open_settings_tab(SettingsTab::General);
                })
                .child(chrome::status_dot(palette.accent, 6.0))
                .child(
                    text(format!("Update v{}", rel.version))
                        .font(compact_style)
                        .color(palette.accent)
                        .truncate(),
                ),
        );
    }

    footer = footer.child(shield_row).child(vault_row).child(utility_row);

    let body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .px(10.0)
        .pb(10.0)
        .gap(8.0)
        .child(spaces_header)
        .child(spaces_list)
        .child(chrome::hairline_h(palette))
        .child(slats_header)
        .child(slats_scroll)
        .child(footer);

    let mut sidebar = col()
        .key("space-sidebar")
        .w(SIDEBAR_WIDTH_EXPANDED)
        .h_full()
        .shrink_by(0.0)
        .fill(palette.rail_bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], palette.border_subtle)
        .clip_soft(0.0)
        .child(header_bar)
        .child(body);

    if let Some(material) = palette.sidebar_material {
        sidebar = sidebar.system_material(material);
    }
    sidebar
}

fn collapsed_view(state: &SlatApp, palette: &ThemePalette, titlebar_inset: f32) -> El {
    let badge_style = palette.text_style(11.0, 600.0, Family::Mono);
    let compact_style = palette.text_style(11.5, 500.0, Family::Sans);

    // Reserve top drag area so macOS traffic lights never collide with sidebar buttons.
    let top_clearance = if titlebar_inset > 0.0 { 38.0 } else { 10.0 };

    let expand_btn = el()
        .key("sidebar-expand-btn")
        .role("button")
        .size(30.0, 26.0)
        .radius(7.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.toggle_sidebar_collapsed();
        })
        .child(text("›").font(compact_style).color(palette.fg_muted));

    let mut spaces_col = col()
        .key("space-pills")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(6.0)
        .items_center()
        .scroll(ScrollSpec::default());

    for (idx, space) in state.workspace.spaces.iter().enumerate() {
        let active = space.id == state.workspace.active_space;
        let sid = space.id;
        let dot_color = palette.space_dot_color(idx);
        let mut pill = el()
            .key(format!("space-pill-{}", space.id.0))
            .role("button")
            .size(32.0, 32.0)
            .radius(9.0)
            .continuous_corners()
            .center()
            .shrink_by(0.0)
            .press_scale(0.94)
            .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                app.switch_space_id(sid);
            })
            .on_secondary_press_local(move |app: &mut SlatApp, _ev: PointerEvent, _tx: &mut Tx| {
                app.open_space_manager(Some(sid));
            });

        if active {
            pill = pill
                .fill(palette.surface_active)
                .border(1.5, dot_color)
                .box_shadow(palette.segment_shadow());
        } else {
            pill = pill
                .fill(palette.well)
                .border(1.0, palette.border_subtle)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press);
        }

        spaces_col = spaces_col.child(
            pill.child(
                text(format!("{}", idx + 1))
                    .font(badge_style)
                    .color(if active { palette.fg } else { palette.fg_muted }),
            ),
        );
    }

    spaces_col = spaces_col.child(
        el().key("space-new-btn")
            .role("button")
            .size(30.0, 26.0)
            .radius(7.0)
            .continuous_corners()
            .center()
            .shrink_by(0.0)
            .fill(Color::TRANSPARENT)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press)
            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                app.open_new_space_modal();
            })
            .child(text("+").font(compact_style).color(palette.fg_muted)),
    );

    let layout_mode = state.workspace.active_space().layout_mode;
    let vault_color = match &state.vault_status {
        VaultStatus::Ready => palette.success,
        VaultStatus::Locked { .. } => palette.warning,
        VaultStatus::NotRunning => palette.fg_subtle,
        VaultStatus::ProtocolMismatch { .. } => palette.danger,
    };

    let bottom_icons = col()
        .w_full()
        .gap(5.0)
        .items_center()
        .shrink_by(0.0)
        .child(chrome::hairline_h(palette))
        .child(
            el().key("layout-mode-pill")
                .role("button")
                .size(30.0, 26.0)
                .radius(7.0)
                .continuous_corners()
                .center()
                .fill(Color::TRANSPARENT)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.dispatch_action(Action::ToggleLayoutMode);
                })
                .child(layout_glyph(layout_mode, palette.fg_muted)),
        )
        .child(
            el().key("overview-pill")
                .role("button")
                .size(30.0, 26.0)
                .radius(7.0)
                .continuous_corners()
                .center()
                .fill(if state.overview.open {
                    palette.surface_active
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.toggle_overview();
                })
                .child(overview_glyph(if state.overview.open {
                    palette.fg
                } else {
                    palette.fg_muted
                })),
        )
        .child(
            el().key("vault-status-pill")
                .role("button")
                .size(30.0, 26.0)
                .radius(7.0)
                .continuous_corners()
                .center()
                .fill(Color::TRANSPARENT)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.dispatch_action(Action::OpenDeadboltPicker);
                })
                .child(chrome::status_dot(vault_color, 7.0)),
        )
        .child(
            el().key("settings-pill")
                .role("button")
                .size(30.0, 26.0)
                .radius(7.0)
                .continuous_corners()
                .center()
                .help("Settings")
                .help_keys([HelpKey::cmd(), HelpKey::text(",")])
                .fill(if state.settings.open {
                    palette.surface_active
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.toggle_settings();
                })
                .child(chrome::settings_icon(
                    if state.settings.open {
                        palette.fg
                    } else {
                        palette.fg_muted
                    },
                    14.0,
                )),
        );

    let mut sidebar = col()
        .key("space-sidebar-collapsed")
        .w(SIDEBAR_WIDTH_COLLAPSED)
        .h_full()
        .pb(10.0)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .shrink_by(0.0)
        .fill(palette.rail_bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], palette.border_subtle)
        .clip_soft(0.0)
        .child(el().w_full().h(top_clearance).shrink_by(0.0).window_drag())
        .child(expand_btn)
        .child(spaces_col)
        .child(bottom_icons);

    if let Some(material) = palette.sidebar_material {
        sidebar = sidebar.system_material(material);
    }
    sidebar
}
