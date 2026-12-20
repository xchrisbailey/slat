//! Compact find-in-page bar (`Cmd+F`).

use crate::state::{SPACE_RAIL_HEIGHT, SlatApp};
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{Color, El, Family, Key, KeyEvent, Transition, Tx, el, row, text, text_input};
use slat_ipc::HostMsg;

fn send_find(app: &mut SlatApp, forward: bool) {
    let query = app.find_bar.query.text.clone();
    if let Some(slat_id) = app.workspace.active_space().focused_slat {
        if query.is_empty() {
            app.find_bar.count = 0;
            app.find_bar.active_ordinal = 0;
            app.engine.send(HostMsg::StopFind { slat_id });
        } else {
            app.engine.send(HostMsg::Find {
                slat_id,
                query,
                forward,
                match_case: false,
            });
        }
    }
}

fn close_find(app: &mut SlatApp) {
    app.find_bar.open = false;
    app.input_mode = slat_core::InputMode::Normal;
    if let Some(slat_id) = app.workspace.active_space().focused_slat {
        app.engine.send(HostMsg::StopFind { slat_id });
    }
}

pub fn view(state: &SlatApp, palette: &ThemePalette) -> El {
    let body_style = palette.text_style(12.5, 450.0, Family::Sans);
    let badge_style = palette.text_style(11.0, 500.0, Family::Mono);

    let input = text_input(&state.find_bar.query, body_style)
        .key("find-input")
        .label("Find in page")
        .w(210.0)
        .px(9.0)
        .py(5.0)
        .radius(6.0)
        .continuous_corners()
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .focus_ring(2.0, 0.0, palette.accent_soft)
        .color(palette.fg)
        .placeholder("Find in page...", palette.fg_subtle)
        .caret(palette.accent, palette.accent_soft)
        .single_line()
        .autofocus()
        .on_edit(|app: &mut SlatApp| &mut app.find_bar.query)
        .on_input_change(|app: &mut SlatApp, _tx| {
            send_find(app, true);
        })
        .on_input_key(|app: &mut SlatApp, ev: &KeyEvent, _tx| match ev.key {
            Key::Escape => {
                close_find(app);
                true
            }
            Key::Enter => {
                send_find(app, !ev.mods.shift);
                true
            }
            _ => false,
        });

    let count_text = if state.find_bar.query.text.is_empty() {
        "0/0".to_string()
    } else {
        format!("{}/{}", state.find_bar.active_ordinal, state.find_bar.count)
    };

    chrome::apply_floating_surface(
        row()
            .key("find-bar")
            .pin(None, Some(SPACE_RAIL_HEIGHT + 10.0), Some(14.0), None)
            .px(10.0)
            .py(6.0)
            .gap(6.0)
            .center_y()
            .clip_soft(0.0)
            .transition(Transition::offset(0.0, -6.0))
            .child(input)
            .child(
                el().px(4.0)
                    .child(text(count_text).font(badge_style).color(palette.fg_muted)),
            )
            .child(
                el().key("find-prev")
                    .role("button")
                    .size(24.0, 24.0)
                    .radius(6.0)
                    .continuous_corners()
                    .center()
                    .shrink_by(0.0)
                    .fill(Color::TRANSPARENT)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press)
                    .press_scale(0.93)
                    .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                        send_find(app, false);
                    })
                    .child(text("↑").font(badge_style).color(palette.fg)),
            )
            .child(
                el().key("find-next")
                    .role("button")
                    .size(24.0, 24.0)
                    .radius(6.0)
                    .continuous_corners()
                    .center()
                    .shrink_by(0.0)
                    .fill(Color::TRANSPARENT)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press)
                    .press_scale(0.93)
                    .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                        send_find(app, true);
                    })
                    .child(text("↓").font(badge_style).color(palette.fg)),
            )
            .child(chrome::close_button("find-close", palette, |app, _tx| {
                close_find(app);
            })),
        palette,
        10.0,
    )
}
