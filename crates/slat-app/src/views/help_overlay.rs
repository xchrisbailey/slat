//! Keybinding cheatsheet modal overlay (`?`, `Cmd+?`, `:help`, or top-rail `?` pill).

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{El, Family, ScrollSpec, Tx, col, el, row, text};
use slat_core::KeymapOverrides;

struct BindingSection {
    title: &'static str,
    entries: Vec<(String, &'static str)>,
}

fn fmt_one(overrides: &KeymapOverrides, id: &str) -> String {
    KeymapOverrides::format_chord(&overrides.effective_key_for(id))
}

fn fmt_pair(overrides: &KeymapOverrides, a: &str, b: &str) -> String {
    format!("{} / {}", fmt_one(overrides, a), fmt_one(overrides, b))
}

fn build_spaces_and_slats(overrides: &KeymapOverrides) -> BindingSection {
    BindingSection {
        title: "Spaces & Slats",
        entries: vec![
            (
                fmt_pair(overrides, "focus_prev_slat", "focus_next_slat"),
                "Focus previous / next Slat",
            ),
            (
                fmt_pair(overrides, "move_slat_left", "move_slat_right"),
                "Move Slat left / right",
            ),
            (
                fmt_one(overrides, "toggle_layout_mode"),
                "Toggle Strip / Tile mode",
            ),
            (
                fmt_pair(overrides, "toggle_overview", "toggle_overview_cmd"),
                "Toggle Space Overview",
            ),
            (
                fmt_one(overrides, "cycle_width_preset"),
                "Cycle Strip width preset",
            ),
            (fmt_one(overrides, "new_slat"), "Open new Slat"),
            (
                fmt_pair(overrides, "close_slat", "close_slat_cmd"),
                "Close focused Slat",
            ),
            (
                fmt_pair(overrides, "reopen_closed_slat", "reopen_closed_slat_cmd"),
                "Reopen closed Slat",
            ),
            ("Cmd+1..9".to_string(), "Switch Space by number"),
            (
                fmt_one(overrides, "open_space_switcher"),
                "Space & Slat switcher",
            ),
        ],
    }
}

fn build_modes_and_deadbolt(overrides: &KeymapOverrides) -> BindingSection {
    BindingSection {
        title: "Modes, Hints & Deadbolt",
        entries: vec![
            (
                fmt_pair(overrides, "enter_hint_mode", "enter_hint_mode_new_slat"),
                "Hint mode (current / new Slat)",
            ),
            (
                fmt_one(overrides, "enter_pass_through"),
                "Pass-through mode (Esc exits)",
            ),
            ("Esc".to_string(), "Exit mode / blur web input"),
            (
                fmt_one(overrides, "open_deadbolt_picker"),
                "Deadbolt autofill picker",
            ),
            (fmt_one(overrides, "toggle_devtools"), "Toggle DevTools"),
            (
                fmt_one(overrides, "toggle_settings"),
                "Toggle Settings panel",
            ),
            (
                format!("{} / Cmd+?", fmt_one(overrides, "toggle_help")),
                "Toggle keybinding cheatsheet",
            ),
            ("Cmd+Q".to_string(), "Quit Slat"),
        ],
    }
}

fn build_navigation_and_scroll(overrides: &KeymapOverrides) -> BindingSection {
    BindingSection {
        title: "Navigation & Scrolling",
        entries: vec![
            (
                fmt_pair(overrides, "open_omnibar", "open_omnibar_cmd"),
                "Omnibar (current Slat)",
            ),
            (
                fmt_one(overrides, "open_omnibar_new_slat"),
                "Omnibar (new Slat)",
            ),
            (
                format!(
                    "{} {} {} {}",
                    fmt_one(overrides, "scroll_down"),
                    fmt_one(overrides, "scroll_up"),
                    fmt_one(overrides, "scroll_left"),
                    fmt_one(overrides, "scroll_right")
                ),
                "Scroll down / up / left / right",
            ),
            (
                format!(
                    "{} (Ctrl+D/U)",
                    fmt_pair(overrides, "scroll_half_down", "scroll_half_up")
                ),
                "Half-page down / up",
            ),
            (
                format!("gg / {}", fmt_one(overrides, "scroll_bottom")),
                "Scroll to top / bottom",
            ),
            (
                fmt_pair(overrides, "go_back", "go_forward"),
                "Back / Forward",
            ),
            (fmt_one(overrides, "reload"), "Reload page"),
            ("yy".to_string(), "Copy current URL"),
            (fmt_one(overrides, "open_find"), "Find in page"),
            (
                fmt_one(overrides, "toggle_downloads"),
                "Open Downloads manager",
            ),
            (
                fmt_one(overrides, "toggle_bookmark"),
                "Bookmark current page",
            ),
            (
                fmt_pair(overrides, "open_bookmarks", "open_history"),
                "Open Bookmarks / History manager",
            ),
            (
                format!(
                    "{} / {} / {}",
                    fmt_one(overrides, "zoom_in"),
                    fmt_one(overrides, "zoom_out"),
                    fmt_one(overrides, "zoom_reset")
                ),
                "Zoom in / out / reset",
            ),
        ],
    }
}

fn omnibar_commands_section() -> BindingSection {
    BindingSection {
        title: "Omnibar :commands",
        entries: vec![
            (":space new <name>".to_string(), "Create a new Space"),
            (":space rename <name>".to_string(), "Rename active Space"),
            (":space delete".to_string(), "Delete active Space"),
            (
                ":space container <shared|name>".to_string(),
                "Set cookie container",
            ),
            (":spaces".to_string(), "Open Space management panel"),
            (":tile / :strip".to_string(), "Switch layout mode"),
            (":overview".to_string(), "Open Space Overview grid"),
            (":shield".to_string(), "Toggle adblock & farbling shield"),
            (":update-filters".to_string(), "Reload local filter lists"),
            (":theme <system|light|dark>".to_string(), "Set UI theme"),
            (":downloads".to_string(), "Open Downloads manager"),
            (":devtools".to_string(), "Toggle DevTools"),
            (":bookmark [folder]".to_string(), "Bookmark current page"),
            (":bookmarks / :history".to_string(), "Open Library manager"),
            (":settings".to_string(), "Open settings panel"),
            (":update".to_string(), "Check for or install Slat updates"),
            (":help".to_string(), "Open this cheatsheet"),
        ],
    }
}

fn render_section(section: &BindingSection, palette: &ThemePalette) -> El {
    let section_style = palette.text_style(12.0, 600.0, Family::Sans);
    let desc_style = palette.text_style(11.5, 450.0, Family::Sans);

    let mut card = col()
        .w_full()
        .min_w(0.0)
        .padding(12.0)
        .gap(7.0)
        .radius(10.0)
        .continuous_corners()
        .fill(palette.card_bg)
        .border(1.0, palette.border_subtle)
        .child(
            el().w_full().min_w(0.0).clip_x().child(
                text(section.title)
                    .font(section_style)
                    .color(palette.fg)
                    .truncate(),
            ),
        );

    for (keys, desc) in &section.entries {
        let key_badge = chrome::kbd_pill(keys, palette);
        let desc_box = el().grow(1.0).min_w(0.0).clip_x().child(
            text(*desc)
                .font(desc_style)
                .color(palette.fg_muted)
                .truncate(),
        );

        card = card.child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .clip_soft(0.0)
                .child(key_badge)
                .child(desc_box),
        );
    }

    card
}

pub fn view(overrides: &KeymapOverrides, palette: &ThemePalette, win_w: f32, win_h: f32) -> El {
    let title_style = palette.title_style(15.0);
    let footer_style = palette.text_style(11.0, 450.0, Family::Sans);

    let dialog_w = (win_w - 48.0).clamp(320.0, 700.0);
    let dialog_max_h = (win_h - 88.0).clamp(240.0, 580.0);
    let scroll_max_h = (dialog_max_h - 108.0).max(120.0);

    let spaces_sec = build_spaces_and_slats(overrides);
    let modes_sec = build_modes_and_deadbolt(overrides);
    let nav_sec = build_navigation_and_scroll(overrides);
    let cmds_sec = omnibar_commands_section();

    let header = row()
        .w_full()
        .min_w(0.0)
        .px(18.0)
        .py(13.0)
        .gap(8.0)
        .center_y()
        .child(
            el().grow(1.0).min_w(0.0).clip_x().child(
                text("Keybindings")
                    .font(title_style)
                    .color(palette.fg)
                    .truncate(),
            ),
        )
        .child(chrome::kbd_pill("? / Esc", palette))
        .child(chrome::close_button(
            "help-close-btn",
            palette,
            |app, _tx| {
                app.close_help();
            },
        ));

    let mut body = col()
        .key("help-overlay-scroll")
        .w_full()
        .min_w(0.0)
        .max_h(scroll_max_h)
        .px(18.0)
        .py(14.0)
        .gap(12.0)
        .scroll(ScrollSpec::default());

    if dialog_w >= 560.0 {
        let left_col = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(12.0)
            .child(render_section(&spaces_sec, palette))
            .child(render_section(&modes_sec, palette));
        let right_col = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(12.0)
            .child(render_section(&nav_sec, palette))
            .child(render_section(&cmds_sec, palette));
        body = body.child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .items_start()
                .child(left_col)
                .child(right_col),
        );
    } else {
        body = body
            .child(render_section(&spaces_sec, palette))
            .child(render_section(&nav_sec, palette))
            .child(render_section(&modes_sec, palette))
            .child(render_section(&cmds_sec, palette));
    }

    let footer = row().w_full().min_w(0.0).px(18.0).py(10.0).child(
        el().grow(1.0).min_w(0.0).clip_x().child(
            text("Option / Option+Shift chords & 3-finger swipes pass through for Spaceman WM.")
                .font(footer_style)
                .color(palette.fg_subtle)
                .truncate(),
        ),
    );

    let dialog = chrome::apply_modal_surface(
        col()
            .key("help-overlay-dialog")
            .role("dialog")
            .w(dialog_w)
            .max_w(dialog_w)
            .max_h(dialog_max_h)
            .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
                app.close_help();
            })
            .child(header)
            .child(chrome::hairline_h(palette))
            .child(body)
            .child(chrome::hairline_h(palette))
            .child(footer),
        palette,
    );

    col()
        .key("help-overlay-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(palette.scrim)
        .child(dialog)
}
