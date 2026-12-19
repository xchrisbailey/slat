//! Compact find-in-page bar (`Cmd+F`).

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use rune::{El, Family, Key, KeyEvent, Mods, TextStyle, Tx, el, row, text, text_input};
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
    let body_style = TextStyle::new(12.5, 450.0).family(Family::Sans);
    let badge_style = TextStyle::new(11.0, 500.0).family(Family::Mono);

    let input = text_input(&state.find_bar.query, body_style)
        .key("find-input")
        .label("Find in page")
        .w(200.0)
        .px(8.0)
        .py(4.0)
        .radius(5.0)
        .fill(palette.well)
        .border(1.0, palette.border)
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

    row()
        .key("find-bar")
        .pin(None, Some(42.0), Some(14.0), None)
        .px(10.0)
        .py(6.0)
        .gap(6.0)
        .radius(8.0)
        .center_y()
        .clip_soft(0.0)
        .fill(palette.surface)
        .border(1.0, palette.border_focus)
        .child(input)
        .child(text(count_text).font(badge_style).color(palette.fg_muted))
        .child(
            el().key("find-prev")
                .role("button")
                .px(6.0)
                .py(2.0)
                .radius(4.0)
                .fill(palette.well)
                .on_press_with(Mods::NONE, |app: &mut SlatApp, _tx: &mut Tx| {
                    send_find(app, false);
                })
                .child(text("↑").font(badge_style).color(palette.fg)),
        )
        .child(
            el().key("find-next")
                .role("button")
                .px(6.0)
                .py(2.0)
                .radius(4.0)
                .fill(palette.well)
                .on_press_with(Mods::NONE, |app: &mut SlatApp, _tx: &mut Tx| {
                    send_find(app, true);
                })
                .child(text("↓").font(badge_style).color(palette.fg)),
        )
        .child(
            el().key("find-close")
                .role("button")
                .px(6.0)
                .py(2.0)
                .radius(4.0)
                .on_press_with(Mods::NONE, |app: &mut SlatApp, _tx: &mut Tx| {
                    close_find(app);
                })
                .child(text("×").font(body_style).color(palette.fg_subtle)),
        )
}
