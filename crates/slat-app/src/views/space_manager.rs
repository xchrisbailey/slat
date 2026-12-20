//! Native Rune Space management modal (`+` / `···` / right-click Space pill, or `:spaces`).

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{
    Color, El, Family, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input,
};
use slat_core::{SpaceContainer, SpaceId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpaceManagerMode {
    #[default]
    Manage,
    Create,
}

#[derive(Debug, Clone, Default)]
pub struct SpaceManagerState {
    pub open: bool,
    pub mode: SpaceManagerMode,
    pub selected_space: Option<SpaceId>,
    pub name_input: TextEdit,
    pub container_isolated: bool,
    pub container_input: TextEdit,
    pub new_name_input: TextEdit,
    pub new_container_isolated: bool,
    pub new_container_input: TextEdit,
    pub confirm_delete: bool,
    pub feedback: Option<String>,
}

fn section_heading(title: &str, palette: &ThemePalette) -> El {
    let heading_style = palette.text_style(12.5, 600.0, Family::Sans);
    el().w_full()
        .min_w(0.0)
        .clip_x()
        .child(text(title).font(heading_style).color(palette.fg).truncate())
}

fn card(key_name: &str, title: &str, palette: &ThemePalette) -> El {
    col()
        .key(key_name)
        .w_full()
        .min_w(0.0)
        .padding(13.0)
        .gap(9.0)
        .radius(10.0)
        .continuous_corners()
        .fill(palette.card_bg)
        .border(1.0, palette.border_subtle)
        .child(section_heading(title, palette))
}

fn segmented_track() -> El {
    row()
        .min_w(0.0)
        .padding(3.0)
        .gap(3.0)
        .radius(8.0)
        .continuous_corners()
        .center_y()
}

fn finish_segmented_track(track: El, palette: &ThemePalette) -> El {
    track.fill(palette.well).border(1.0, palette.border_subtle)
}

fn segment_chip(
    key_name: &str,
    label: &str,
    active: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let chip_style = palette.text_style(11.5, if active { 600.0 } else { 500.0 }, Family::Sans);
    let mut chip = el()
        .key(key_name)
        .role("button")
        .px(10.0)
        .py(4.5)
        .radius(6.0)
        .continuous_corners()
        .shrink_by(0.0)
        .press_scale(0.97)
        .on_press(on_press);
    if active {
        chip = chip
            .fill(palette.surface)
            .box_shadow(palette.segment_shadow())
            .border(1.0, palette.border_subtle);
    } else {
        chip = chip
            .fill(Color::TRANSPARENT)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press);
    }
    chip.child(text(label).font(chip_style).color(if active {
        palette.fg
    } else {
        palette.fg_muted
    }))
}

fn action_button(
    key_name: &str,
    label: &str,
    primary: bool,
    danger: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let btn_style = palette.text_style(11.5, 600.0, Family::Sans);
    let mut btn = el()
        .key(key_name)
        .role("button")
        .px(11.0)
        .py(6.0)
        .radius(7.0)
        .continuous_corners()
        .shrink_by(0.0)
        .press_scale(0.96)
        .on_press(on_press);

    let text_color = if danger {
        btn = btn
            .fill(palette.danger)
            .hover_brightness(1.06)
            .press_brightness(0.94);
        palette.accent_fg
    } else if primary {
        btn = btn
            .fill(palette.accent)
            .hover_brightness(1.06)
            .press_brightness(0.94);
        palette.accent_fg
    } else {
        btn = btn
            .fill(palette.surface)
            .border(1.0, palette.border)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press);
        palette.fg_muted
    };

    btn.child(text(label).font(btn_style).color(text_color))
}

fn single_line_field(
    key_name: &str,
    label: &str,
    placeholder: &str,
    value: &TextEdit,
    palette: &ThemePalette,
    accessor: fn(&mut SlatApp) -> &mut TextEdit,
    on_submit: fn(&mut SlatApp),
) -> El {
    let input_style = palette.text_style(11.5, 450.0, Family::Mono);
    text_input(value, input_style)
        .key(key_name)
        .label(label)
        .grow(1.0)
        .min_w(0.0)
        .px(10.0)
        .py(6.5)
        .radius(7.0)
        .continuous_corners()
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .focus_ring(2.0, 0.0, palette.accent_soft)
        .color(palette.fg)
        .placeholder(placeholder, palette.fg_subtle)
        .caret(palette.accent, palette.accent_soft)
        .single_line()
        .on_edit(accessor)
        .on_submit(move |app: &mut SlatApp, _tx: &mut Tx| {
            on_submit(app);
        })
        .on_input_key(|app: &mut SlatApp, ev: &KeyEvent, _tx| match ev.key {
            Key::Escape => {
                app.close_space_manager();
                true
            }
            _ => false,
        })
}

fn render_create_pane(state: &SlatApp, palette: &ThemePalette, max_h: f32) -> El {
    let body_style = palette.text_style(11.5, 450.0, Family::Sans);
    let sub_style = palette.text_style(11.0, 500.0, Family::Sans);
    let mono_style = palette.text_style(11.0, 500.0, Family::Mono);

    let mgr = &state.space_manager;
    let raw_id = if mgr.new_container_input.text.trim().is_empty() {
        mgr.new_name_input.text.as_str()
    } else {
        mgr.new_container_input.text.as_str()
    };
    let preview_id = SpaceContainer::normalize_id(raw_id)
        .unwrap_or_else(|| "shared (provide letters or digits)".to_string());

    let name_card = card("space-mgr-create-name-card", "New Space", palette)
        .child(
            text("Give this Space a name and choose whether it shares cookies or runs isolated.")
                .font(body_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(
            row().w_full().min_w(0.0).child(
                single_line_field(
                    "space-mgr-new-name",
                    "Space name",
                    "e.g. Work, Research, Personal",
                    &mgr.new_name_input,
                    palette,
                    |app| &mut app.space_manager.new_name_input,
                    SlatApp::submit_new_space_from_manager,
                )
                .autofocus(),
            ),
        );

    let container_track = finish_segmented_track(
        segmented_track()
            .child(segment_chip(
                "space-mgr-new-container-shared",
                "Shared",
                !mgr.new_container_isolated,
                palette,
                |app, _tx| {
                    app.space_manager.new_container_isolated = false;
                },
            ))
            .child(segment_chip(
                "space-mgr-new-container-isolated",
                "Isolated",
                mgr.new_container_isolated,
                palette,
                |app, _tx| {
                    app.space_manager.new_container_isolated = true;
                },
            )),
        palette,
    );

    let mut container_card = card("space-mgr-create-container-card", "Cookie Container", palette)
        .child(
            text("Isolated containers keep cookies, logins, and site storage separate from other Spaces.")
                .font(body_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(row().w_full().min_w(0.0).child(container_track));

    if mgr.new_container_isolated {
        container_card = container_card
            .child(
                text("Container ID (optional; defaults from Space name)")
                    .font(sub_style)
                    .color(palette.fg_muted)
                    .w_full()
                    .wrap(),
            )
            .child(row().w_full().min_w(0.0).child(single_line_field(
                "space-mgr-new-container-id",
                "Container identifier",
                "e.g. work",
                &mgr.new_container_input,
                palette,
                |app| &mut app.space_manager.new_container_input,
                SlatApp::submit_new_space_from_manager,
            )))
            .child(
                el().key("space-mgr-new-container-preview")
                    .w_full()
                    .min_w(0.0)
                    .clip_x()
                    .child(
                        text(format!("Normalized ID: {preview_id}"))
                            .font(mono_style)
                            .color(palette.fg_subtle)
                            .truncate(),
                    ),
            );
    }

    let actions = row()
        .key("space-mgr-create-actions")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(action_button(
            "space-mgr-create-submit",
            "Create Space",
            true,
            false,
            palette,
            |app, _tx| app.submit_new_space_from_manager(),
        ))
        .child(action_button(
            "space-mgr-create-cancel",
            "Cancel",
            false,
            false,
            palette,
            |app, _tx| {
                if app.workspace.spaces.is_empty() {
                    app.close_space_manager();
                } else {
                    app.set_space_manager_mode(SpaceManagerMode::Manage);
                }
            },
        ));

    col()
        .key("space-mgr-pane-create")
        .w_full()
        .min_w(0.0)
        .max_h(max_h)
        .px(18.0)
        .py(14.0)
        .gap(12.0)
        .scroll(ScrollSpec::default())
        .child(name_card)
        .child(container_card)
        .child(actions)
}

fn render_manage_pane(
    state: &SlatApp,
    palette: &ThemePalette,
    dialog_w: f32,
    scroll_max_h: f32,
) -> El {
    let body_style = palette.text_style(11.5, 450.0, Family::Sans);
    let sub_style = palette.text_style(11.0, 500.0, Family::Sans);
    let badge_style = palette.text_style(10.0, 600.0, Family::Mono);

    let mgr = &state.space_manager;
    let selected_id = mgr
        .selected_space
        .filter(|id| state.workspace.space(*id).is_some())
        .unwrap_or(state.workspace.active_space);
    let selected_space = state
        .workspace
        .space(selected_id)
        .unwrap_or_else(|| state.workspace.active_space());
    let is_active_space = selected_space.id == state.workspace.active_space;
    let space_pos = state
        .workspace
        .spaces
        .iter()
        .position(|s| s.id == selected_space.id)
        .unwrap_or(0);
    let space_count = state.workspace.spaces.len();

    let raw_cid = if mgr.container_input.text.trim().is_empty() {
        selected_space.name.as_str()
    } else {
        mgr.container_input.text.as_str()
    };
    let preview_cid = SpaceContainer::normalize_id(raw_cid)
        .unwrap_or_else(|| "shared (provide letters or digits)".to_string());

    let mut details_card = card("space-mgr-details-card", "Space Details", palette).child(
        row()
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .center_y()
            .child(single_line_field(
                "space-mgr-edit-name",
                "Space name",
                "Space name",
                &mgr.name_input,
                palette,
                |app| &mut app.space_manager.name_input,
                SlatApp::save_selected_space_from_manager,
            ))
            .child(action_button(
                "space-mgr-save-btn",
                "Save",
                true,
                false,
                palette,
                |app, _tx| app.save_selected_space_from_manager(),
            )),
    );

    let mut quick_row = row()
        .key("space-mgr-quick-actions")
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y();
    if !is_active_space {
        let sid = selected_space.id;
        quick_row = quick_row.child(action_button(
            "space-mgr-switch-btn",
            "Switch",
            false,
            false,
            palette,
            move |app, _tx| app.switch_space_id(sid),
        ));
    }
    if space_pos > 0 {
        let sid = selected_space.id;
        quick_row = quick_row.child(action_button(
            "space-mgr-move-up",
            "Move Left",
            false,
            false,
            palette,
            move |app, _tx| {
                app.reorder_space_delta(sid, -1);
            },
        ));
    }
    if space_pos + 1 < space_count {
        let sid = selected_space.id;
        quick_row = quick_row.child(action_button(
            "space-mgr-move-down",
            "Move Right",
            false,
            false,
            palette,
            move |app, _tx| {
                app.reorder_space_delta(sid, 1);
            },
        ));
    }
    details_card = details_card.child(quick_row);

    let container_track = finish_segmented_track(
        segmented_track()
            .child(segment_chip(
                "space-mgr-container-shared",
                "Shared",
                !mgr.container_isolated,
                palette,
                |app, _tx| {
                    app.space_manager.container_isolated = false;
                },
            ))
            .child(segment_chip(
                "space-mgr-container-isolated",
                "Isolated",
                mgr.container_isolated,
                palette,
                |app, _tx| {
                    app.space_manager.container_isolated = true;
                },
            )),
        palette,
    );

    let mut container_card = card("space-mgr-container-card", "Storage Container", palette)
        .child(
            text("Changing a Space's container recreates open Slats inside it with the updated cookie profile.")
                .font(body_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(row().w_full().min_w(0.0).child(container_track));

    if mgr.container_isolated {
        container_card = container_card
            .child(
                row()
                    .key("space-mgr-container-row")
                    .w_full()
                    .min_w(0.0)
                    .gap(6.0)
                    .center_y()
                    .child(single_line_field(
                        "space-mgr-container-id",
                        "Container identifier",
                        "e.g. work",
                        &mgr.container_input,
                        palette,
                        |app| &mut app.space_manager.container_input,
                        SlatApp::save_selected_space_from_manager,
                    ))
                    .child(action_button(
                        "space-mgr-container-apply",
                        "Apply",
                        false,
                        false,
                        palette,
                        |app, _tx| app.save_selected_space_from_manager(),
                    )),
            )
            .child(
                el().key("space-mgr-container-preview")
                    .w_full()
                    .min_w(0.0)
                    .clip_x()
                    .child(
                        text(format!("Effective ID: {preview_cid}"))
                            .font(badge_style)
                            .color(palette.fg_subtle)
                            .truncate(),
                    ),
            );
    } else {
        container_card = container_card.child(
            row()
                .key("space-mgr-container-shared-actions")
                .w_full()
                .min_w(0.0)
                .child(action_button(
                    "space-mgr-container-apply",
                    "Apply Shared Profile",
                    false,
                    false,
                    palette,
                    |app, _tx| app.save_selected_space_from_manager(),
                )),
        );
    }

    let mut content_col = col()
        .key("space-mgr-pane-manage-cards")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(details_card)
        .child(container_card);

    if space_count > 1
        && let Some(focused_slat) = state.workspace.active_space().focused()
    {
        let active_id = state.workspace.active_space;
        let slat_label = if focused_slat.title.is_empty() {
            focused_slat.url.clone()
        } else {
            focused_slat.title.clone()
        };
        let mut move_card = card("space-mgr-move-slat-card", "Move Focused Slat", palette).child(
            el().w_full().min_w(0.0).clip_x().child(
                text(format!("Current: {slat_label}"))
                    .font(sub_style)
                    .color(palette.fg_muted)
                    .truncate(),
            ),
        );
        let other_spaces: Vec<(SpaceId, String)> = state
            .workspace
            .spaces
            .iter()
            .filter(|s| s.id != active_id)
            .map(|s| (s.id, s.name.clone()))
            .collect();
        for (chunk_idx, pair) in other_spaces.chunks(2).enumerate() {
            let mut target_row = row()
                .key(format!("space-mgr-move-row-{chunk_idx}"))
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .center_y();
            for (target_id, target_name) in pair {
                let tid = *target_id;
                target_row = target_row.child(action_button(
                    &format!("space-mgr-move-slat-to-{}", tid.0),
                    &format!("Move to {target_name}"),
                    false,
                    false,
                    palette,
                    move |app, _tx| {
                        app.move_focused_slat_to_space(tid);
                    },
                ));
            }
            move_card = move_card.child(target_row);
        }
        content_col = content_col.child(move_card);
    }

    let mut delete_card = card("space-mgr-delete-card", "Delete Space", palette);
    if space_count <= 1 {
        delete_card = delete_card.child(
            el().key("space-mgr-delete-last-note").child(
                text("At least one Space is required; create another Space before deleting this one.")
                    .font(body_style)
                    .color(palette.fg_subtle)
                    .w_full()
                    .wrap(),
            ),
        );
    } else if mgr.confirm_delete {
        let sid = selected_space.id;
        delete_card = delete_card
            .child(
                el().key("space-mgr-delete-warn").child(
                    text(format!(
                        "Delete \"{}\"? Its {} Slats will move to recently closed history.",
                        selected_space.name,
                        selected_space.slats.len()
                    ))
                    .font(body_style)
                    .color(palette.danger)
                    .w_full()
                    .wrap(),
                ),
            )
            .child(
                row()
                    .key("space-mgr-delete-confirm-row")
                    .w_full()
                    .min_w(0.0)
                    .gap(6.0)
                    .child(action_button(
                        "space-mgr-delete-confirm",
                        "Confirm Delete",
                        false,
                        true,
                        palette,
                        move |app, _tx| {
                            app.delete_space_by_id(sid);
                        },
                    ))
                    .child(action_button(
                        "space-mgr-delete-cancel",
                        "Cancel",
                        false,
                        false,
                        palette,
                        |app, _tx| {
                            app.space_manager.confirm_delete = false;
                        },
                    )),
            );
    } else {
        delete_card = delete_card
            .child(
                el().key("space-mgr-delete-hint").child(
                    text("Closed Slats remain available via X / Cmd+Shift+T.")
                        .font(body_style)
                        .color(palette.fg_muted)
                        .w_full()
                        .wrap(),
                ),
            )
            .child(
                row()
                    .key("space-mgr-delete-btn-row")
                    .w_full()
                    .min_w(0.0)
                    .child(action_button(
                        "space-mgr-delete-btn",
                        &format!("Delete \"{}\"", selected_space.name),
                        false,
                        false,
                        palette,
                        |app, _tx| {
                            app.space_manager.confirm_delete = true;
                        },
                    )),
            );
    }
    content_col = content_col.child(delete_card);

    if dialog_w >= 560.0 {
        let mut sidebar = col()
            .key("space-mgr-list")
            .w(180.0)
            .max_h(scroll_max_h)
            .shrink_by(0.0)
            .px(10.0)
            .py(12.0)
            .gap(4.0)
            .scroll(ScrollSpec::default());

        for (idx, sp) in state.workspace.spaces.iter().enumerate() {
            let sid = sp.id;
            let selected = sp.id == selected_space.id;
            let active = sp.id == state.workspace.active_space;
            let item_style =
                palette.text_style(12.0, if selected { 600.0 } else { 500.0 }, Family::Sans);
            let mut item = row()
                .key(format!("space-mgr-item-{}", sid.0))
                .role("option")
                .w_full()
                .min_w(0.0)
                .px(9.0)
                .py(7.0)
                .gap(6.0)
                .radius(7.0)
                .continuous_corners()
                .center_y()
                .press_scale(0.98)
                .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                    app.select_space_in_manager(sid);
                });
            if selected {
                item = item.fill(palette.surface_active);
            } else {
                item = item
                    .fill(Color::TRANSPARENT)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press);
            }
            if active {
                item = item.child(chrome::status_dot(palette.accent, 5.5));
            } else {
                item = item.child(
                    text(format!("{}", idx + 1))
                        .font(badge_style)
                        .color(palette.fg_subtle),
                );
            }
            item = item.child(
                el().grow(1.0).min_w(0.0).clip_x().child(
                    text(sp.name.clone())
                        .font(item_style)
                        .color(if selected {
                            palette.fg
                        } else {
                            palette.fg_muted
                        })
                        .truncate(),
                ),
            );
            if let Some(cid) = sp.container.badge_label() {
                item = item.child(
                    el().px(5.0)
                        .py(1.0)
                        .radius(999.0)
                        .shrink_by(0.0)
                        .fill(palette.pill_bg)
                        .child(text(cid).font(badge_style).color(palette.pill_fg)),
                );
            }
            item = item.child(
                text(format!("{}", sp.slats.len()))
                    .font(badge_style)
                    .color(palette.fg_subtle),
            );
            sidebar = sidebar.child(item);
        }

        let content_scroll = col()
            .key("space-mgr-content-scroll")
            .grow(1.0)
            .min_w(0.0)
            .max_h(scroll_max_h)
            .px(16.0)
            .py(14.0)
            .gap(12.0)
            .border_sides([0.0, 0.0, 0.0, 1.0], palette.border_subtle)
            .scroll(ScrollSpec::default())
            .child(content_col);

        row()
            .key("space-mgr-pane-manage")
            .w_full()
            .min_w(0.0)
            .items_start()
            .child(sidebar)
            .child(content_scroll)
    } else {
        let mut space_chips = row().key("space-mgr-list").gap(6.0).center_y();
        for sp in &state.workspace.spaces {
            let sid = sp.id;
            let selected = sp.id == selected_space.id;
            space_chips = space_chips.child(segment_chip(
                &format!("space-mgr-item-{}", sid.0),
                &sp.name,
                selected,
                palette,
                move |app, _tx| app.select_space_in_manager(sid),
            ));
        }

        let content_scroll = col()
            .key("space-mgr-content-scroll")
            .w_full()
            .min_w(0.0)
            .max_h(scroll_max_h)
            .gap(12.0)
            .scroll(ScrollSpec::default())
            .child(content_col);

        col()
            .key("space-mgr-pane-manage")
            .w_full()
            .min_w(0.0)
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .scroll(ScrollSpec::default())
                    .child(finish_segmented_track(space_chips, palette)),
            )
            .child(content_scroll)
    }
}

pub fn view(state: &SlatApp, palette: &ThemePalette, win_w: f32, win_h: f32) -> El {
    let title_style = palette.title_style(15.0);
    let mono_style = palette.text_style(11.0, 450.0, Family::Mono);

    let dialog_w = (win_w - 48.0).clamp(320.0, 680.0);
    let dialog_max_h = (win_h - 88.0).clamp(260.0, 560.0);
    let scroll_max_h = (dialog_max_h - 116.0).max(120.0);

    let mode_track = finish_segmented_track(
        segmented_track()
            .child(segment_chip(
                "space-mgr-mode-manage",
                "Manage",
                state.space_manager.mode == SpaceManagerMode::Manage,
                palette,
                |app, _tx| app.set_space_manager_mode(SpaceManagerMode::Manage),
            ))
            .child(segment_chip(
                "space-mgr-mode-create",
                "New Space",
                state.space_manager.mode == SpaceManagerMode::Create,
                palette,
                |app, _tx| app.set_space_manager_mode(SpaceManagerMode::Create),
            )),
        palette,
    );

    let header = row()
        .key("space-mgr-header")
        .w_full()
        .min_w(0.0)
        .px(18.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .child(
            el().grow(1.0).min_w(0.0).clip_x().child(
                text("Spaces")
                    .font(title_style)
                    .color(palette.fg)
                    .truncate(),
            ),
        )
        .child(mode_track)
        .child(chrome::close_button(
            "space-mgr-close-btn",
            palette,
            |app, _tx| app.close_space_manager(),
        ));

    let body = match state.space_manager.mode {
        SpaceManagerMode::Manage => render_manage_pane(state, palette, dialog_w, scroll_max_h),
        SpaceManagerMode::Create => render_create_pane(state, palette, scroll_max_h),
    };

    let footer_text = state
        .space_manager
        .feedback
        .as_deref()
        .unwrap_or("Tip: Right-click any Space pill to manage or isolate cookies");

    let footer = row()
        .key("space-mgr-footer")
        .w_full()
        .min_w(0.0)
        .px(18.0)
        .py(10.0)
        .gap(8.0)
        .center_y()
        .child(
            el().grow(1.0).min_w(0.0).clip_x().child(
                text(footer_text)
                    .font(mono_style)
                    .color(if state.space_manager.feedback.is_some() {
                        palette.accent
                    } else {
                        palette.fg_subtle
                    })
                    .truncate(),
            ),
        )
        .child(action_button(
            "space-mgr-footer-new",
            "+ New Space",
            false,
            false,
            palette,
            |app, _tx| app.set_space_manager_mode(SpaceManagerMode::Create),
        ));

    let dialog = chrome::apply_modal_surface(
        col()
            .key("space-mgr-dialog")
            .role("dialog")
            .w(dialog_w)
            .max_w(dialog_w)
            .max_h(dialog_max_h)
            .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
                app.close_space_manager();
            })
            .child(header)
            .child(chrome::hairline_h(palette))
            .child(body)
            .child(chrome::hairline_h(palette))
            .child(footer),
        palette,
    );

    col()
        .key("space-mgr-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(palette.scrim)
        .child(dialog)
}
