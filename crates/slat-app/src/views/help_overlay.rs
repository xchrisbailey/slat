//! Keybinding cheatsheet modal overlay (`?`, `Cmd+?`, `:help`, or top-rail `?` pill).

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use rune::{Color, El, Family, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text};

struct BindingSection {
    title: &'static str,
    entries: &'static [(&'static str, &'static str)],
}

const SPACES_AND_SLATS: BindingSection = BindingSection {
    title: "Spaces & Slats",
    entries: &[
        ("[ / ]", "Focus previous / next Slat"),
        ("{ / }", "Move Slat left / right"),
        ("t", "Toggle Strip / Tile mode"),
        ("r", "Cycle Strip width preset"),
        ("Cmd+T", "Open new Slat"),
        ("x / Cmd+W", "Close focused Slat"),
        ("X / Cmd+Shift+T", "Reopen closed Slat"),
        ("Cmd+1..9", "Switch Space by number"),
        ("Cmd+K", "Space & Slat switcher"),
    ],
};

const MODES_AND_DEADBOLT: BindingSection = BindingSection {
    title: "Modes, Hints & Deadbolt",
    entries: &[
        ("f / F", "Hint mode (current / new Slat)"),
        ("i", "Pass-through mode (Esc exits)"),
        ("Esc", "Exit mode / blur web input"),
        ("Cmd+Shift+P", "Deadbolt autofill picker"),
        ("Cmd+,", "Toggle Settings panel"),
        ("? / Cmd+?", "Toggle keybinding cheatsheet"),
        ("Cmd+Q", "Quit Slat"),
    ],
};

const NAVIGATION_AND_SCROLL: BindingSection = BindingSection {
    title: "Navigation & Scrolling",
    entries: &[
        ("o / Cmd+L", "Omnibar (current Slat)"),
        ("O", "Omnibar (new Slat)"),
        ("j k h l", "Scroll down / up / left / right"),
        ("d / u", "Half-page down / up (Ctrl+D/U)"),
        ("gg / G", "Scroll to top / bottom"),
        ("H / L", "Back / Forward"),
        ("Cmd+R", "Reload page"),
        ("yy", "Copy current URL"),
        ("Cmd+F", "Find in page"),
        ("Cmd++ / - / 0", "Zoom in / out / reset"),
    ],
};

const OMNIBAR_COMMANDS: BindingSection = BindingSection {
    title: "Omnibar :commands",
    entries: &[
        (":space new <name>", "Create a new Space"),
        (":space rename <name>", "Rename active Space"),
        (":space container <shared|name>", "Set cookie container"),
        (":tile / :strip", "Switch layout mode"),
        (":shield", "Toggle adblock & farbling shield"),
        (":update-filters", "Reload local filter lists"),
        (":theme <system|light|dark>", "Set UI theme"),
        (":settings", "Open settings panel"),
        (":help", "Open this cheatsheet"),
    ],
};

fn render_section(section: &BindingSection, palette: &ThemePalette) -> El {
    let section_style = TextStyle::new(11.5, 600.0).family(Family::Sans);
    let key_style = TextStyle::new(11.0, 550.0).family(Family::Mono);
    let desc_style = TextStyle::new(11.5, 450.0).family(Family::Sans);

    let mut box_col = col().w_full().min_w(0.0).gap(5.0);
    box_col = box_col.child(
        el().w_full().min_w(0.0).clip_x().child(
            text(section.title)
                .font(section_style)
                .color(palette.accent)
                .truncate(),
        ),
    );

    for (keys, desc) in section.entries {
        let key_badge = el()
            .px(6.0)
            .py(2.0)
            .radius(4.0)
            .shrink_by(0.0)
            .fill(palette.well)
            .border(1.0, palette.border)
            .child(text(*keys).font(key_style).color(palette.fg));

        let desc_box = el().grow(1.0).min_w(0.0).clip_x().child(
            text(*desc)
                .font(desc_style)
                .color(palette.fg_muted)
                .truncate(),
        );

        box_col = box_col.child(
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

    box_col
}

pub fn view(palette: &ThemePalette, win_w: f32, win_h: f32) -> El {
    let title_style = TextStyle::new(14.0, 600.0).family(Family::Sans);
    let mono_style = TextStyle::new(11.0, 450.0).family(Family::Mono);
    let footer_style = TextStyle::new(11.0, 450.0).family(Family::Sans);

    let dialog_w = (win_w - 48.0).clamp(320.0, 680.0);
    let dialog_max_h = (win_h - 96.0).clamp(240.0, 560.0);
    let scroll_max_h = (dialog_max_h - 96.0).max(120.0);

    let header = row()
        .w_full()
        .min_w(0.0)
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
        .child(
            text("Esc or ? to close")
                .font(mono_style)
                .color(palette.fg_subtle),
        )
        .child(
            el().key("help-close-btn")
                .role("button")
                .px(7.0)
                .py(2.0)
                .radius(5.0)
                .shrink_by(0.0)
                .fill(palette.well)
                .border(1.0, palette.border)
                .on_press_with(Mods::NONE, |app: &mut SlatApp, _tx: &mut Tx| {
                    app.close_help();
                })
                .child(text("×").font(mono_style).color(palette.fg_muted)),
        );

    let mut body = col()
        .key("help-overlay-scroll")
        .w_full()
        .min_w(0.0)
        .max_h(scroll_max_h)
        .gap(12.0)
        .scroll(ScrollSpec::default());

    if dialog_w >= 560.0 {
        let left_col = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(12.0)
            .child(render_section(&SPACES_AND_SLATS, palette))
            .child(render_section(&MODES_AND_DEADBOLT, palette));
        let right_col = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(12.0)
            .child(render_section(&NAVIGATION_AND_SCROLL, palette))
            .child(render_section(&OMNIBAR_COMMANDS, palette));
        body = body.child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(16.0)
                .items_start()
                .child(left_col)
                .child(right_col),
        );
    } else {
        body = body
            .child(render_section(&SPACES_AND_SLATS, palette))
            .child(render_section(&NAVIGATION_AND_SCROLL, palette))
            .child(render_section(&MODES_AND_DEADBOLT, palette))
            .child(render_section(&OMNIBAR_COMMANDS, palette));
    }

    let footer = el().w_full().min_w(0.0).clip_x().child(
        text("Option / Option+Shift chords & 3-finger swipes pass through for Spaceman WM.")
            .font(footer_style)
            .color(palette.fg_subtle)
            .truncate(),
    );

    let dialog = col()
        .key("help-overlay-dialog")
        .role("dialog")
        .w(dialog_w)
        .max_w(dialog_w)
        .max_h(dialog_max_h)
        .padding(14.0)
        .gap(10.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(palette.surface)
        .border(1.0, palette.border_focus)
        .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
            app.close_help();
        })
        .child(header)
        .child(body)
        .child(footer);

    el().key("help-overlay-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pt(48.0)
        .items_center()
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.35,
        })
        .child(dialog)
}
