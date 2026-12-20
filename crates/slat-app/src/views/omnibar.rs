//! Floating Omnibar (`Cmd+L`, `o`, `O`, `Cmd+K`) with URL/search, FTS5 history, Spaces, and `:commands`.

use crate::state::{OmnibarMode, SlatApp};
use crate::theme::ThemePalette;
use rune::{
    Color, El, Family, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, row, text,
    text_input,
};

#[derive(Debug, Clone)]
pub enum OmnibarEntry {
    History {
        url: String,
        title: String,
    },
    Space {
        id: slat_core::SpaceId,
        name: String,
        count: usize,
    },
    Slat {
        id: slat_core::SlatId,
        title: String,
        url: String,
    },
    CommandHint {
        cmd: &'static str,
        desc: &'static str,
    },
}

pub fn build_entries(state: &SlatApp) -> Vec<OmnibarEntry> {
    let q = state.omnibar.query.text.trim();
    let q_lower = q.to_ascii_lowercase();
    let mut out = Vec::new();

    if q.starts_with(':') {
        let commands = [
            (":space new <name>", "Create a new Space"),
            (":space rename <name>", "Rename active Space"),
            (
                ":space container <shared|name>",
                "Set Space cookie container",
            ),
            (":tile", "Switch active Space to Tile mode"),
            (":strip", "Switch active Space to Strip mode"),
            (":shield", "Toggle adblock shield for current site"),
            (":update-filters", "Reload local filter lists"),
            (":theme <system|light|dark>", "Set UI theme"),
            (":settings", "Open Slat settings panel"),
            (":help", "Show keybinding cheatsheet"),
        ];
        for (cmd, desc) in commands {
            if q_lower == ":" || cmd.contains(&q_lower) {
                out.push(OmnibarEntry::CommandHint { cmd, desc });
            }
        }
        return out;
    }

    if state.omnibar.mode == OmnibarMode::SpaceSwitcher || q_lower.is_empty() {
        for sp in &state.workspace.spaces {
            if q_lower.is_empty() || sp.name.to_ascii_lowercase().contains(&q_lower) {
                out.push(OmnibarEntry::Space {
                    id: sp.id,
                    name: sp.name.clone(),
                    count: sp.slats.len(),
                });
            }
        }
    }

    for sp in &state.workspace.spaces {
        for sl in &sp.slats {
            if !q_lower.is_empty()
                && (sl.title.to_ascii_lowercase().contains(&q_lower)
                    || sl.url.to_ascii_lowercase().contains(&q_lower))
            {
                out.push(OmnibarEntry::Slat {
                    id: sl.id,
                    title: sl.title.clone(),
                    url: sl.url.clone(),
                });
            }
        }
    }

    for hit in &state.omnibar.history_hits {
        out.push(OmnibarEntry::History {
            url: hit.url.clone(),
            title: hit.title.clone(),
        });
    }

    out.truncate(10);
    out
}

fn execute_selected(app: &mut SlatApp) -> bool {
    let entries = build_entries(app);
    if let Some(entry) = entries.get(app.omnibar.selected).cloned() {
        match entry {
            OmnibarEntry::History { url, .. } => {
                app.submit_omnibar(&url);
                return true;
            }
            OmnibarEntry::Space { id, .. } => {
                app.omnibar.open = false;
                app.input_mode = slat_core::InputMode::Normal;
                app.switch_space_id(id);
                return true;
            }
            OmnibarEntry::Slat { id, .. } => {
                app.omnibar.open = false;
                app.input_mode = slat_core::InputMode::Normal;
                app.focus_slat(id);
                return true;
            }
            OmnibarEntry::CommandHint { cmd, .. } => {
                let raw = app.omnibar.query.text.trim().to_string();
                if raw.contains(' ') || !cmd.contains('<') {
                    let target = if raw.len() > 1 { &raw } else { cmd };
                    app.submit_omnibar(target);
                } else {
                    let prefix = cmd.split('<').next().unwrap_or(cmd);
                    app.omnibar.query = rune::TextEdit::new(prefix);
                }
                return true;
            }
        }
    }
    let raw = app.omnibar.query.text.clone();
    app.submit_omnibar(&raw);
    true
}

fn handle_key(app: &mut SlatApp, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    let count = build_entries(app).len();
    match ev.key {
        Key::Escape => {
            app.omnibar.open = false;
            app.input_mode = slat_core::InputMode::Normal;
            true
        }
        Key::Down if count > 0 => {
            app.omnibar.selected = (app.omnibar.selected + 1) % count;
            true
        }
        Key::Up if count > 0 => {
            app.omnibar.selected = if app.omnibar.selected == 0 {
                count - 1
            } else {
                app.omnibar.selected - 1
            };
            true
        }
        Key::Enter => {
            let raw = app.omnibar.query.text.trim().to_string();
            if raw.starts_with(':')
                || raw.contains('.')
                || raw.contains("://")
                || app.omnibar.selected == 0 && build_entries(app).is_empty()
            {
                app.submit_omnibar(&raw);
                true
            } else {
                execute_selected(app)
            }
        }
        _ => false,
    }
}

pub fn view(state: &SlatApp, palette: &ThemePalette) -> El {
    let body_style = TextStyle::new(13.5, 450.0).family(Family::Sans);
    let sub_style = TextStyle::new(11.5, 400.0).family(Family::Mono);

    let placeholder = match state.omnibar.mode {
        OmnibarMode::NavigateCurrent => "Enter URL, search, or :command...",
        OmnibarMode::NavigateNewSlat => "Open URL or search in new Slat...",
        OmnibarMode::SpaceSwitcher => "Switch Space, Slat, or run :command...",
    };

    let input = text_input(&state.omnibar.query, body_style)
        .key("omnibar-input")
        .label("Omnibar")
        .w_full()
        .px(12.0)
        .py(9.0)
        .radius(8.0)
        .fill(palette.well)
        .border(1.0, palette.accent)
        .color(palette.fg)
        .placeholder(placeholder, palette.fg_subtle)
        .caret(palette.accent, palette.accent_soft)
        .single_line()
        .autofocus()
        .on_edit(|app: &mut SlatApp| &mut app.omnibar.query)
        .on_input_change(|app: &mut SlatApp, _tx| {
            app.omnibar.selected = 0;
            app.refresh_omnibar_hits();
        })
        .on_submit(|app: &mut SlatApp, _tx: &mut Tx| {
            let raw = app.omnibar.query.text.clone();
            app.submit_omnibar(&raw);
        })
        .on_input_key(handle_key);

    let entries = build_entries(state);
    let selected = state.omnibar.selected.min(entries.len().saturating_sub(1));

    let mut list = col()
        .key("omnibar-list")
        .role("listbox")
        .w_full()
        .max_h(280.0)
        .gap(2.0)
        .scroll(ScrollSpec::default());

    for (idx, entry) in entries.into_iter().enumerate() {
        let is_sel = idx == selected;
        let (primary, secondary) = match &entry {
            OmnibarEntry::History { title, url } => (title.clone(), url.clone()),
            OmnibarEntry::Space { name, count, .. } => {
                (format!("Space: {name}"), format!("{count} slats"))
            }
            OmnibarEntry::Slat { title, url, .. } => (title.clone(), url.clone()),
            OmnibarEntry::CommandHint { cmd, desc } => ((*cmd).to_string(), (*desc).to_string()),
        };

        let entry_clone = entry.clone();
        list = list.child(
            row()
                .key(format!("omnibar-item-{idx}"))
                .role("option")
                .w_full()
                .min_w(0.0)
                .px(10.0)
                .py(6.0)
                .gap(8.0)
                .radius(6.0)
                .center_y()
                .clip_soft(0.0)
                .fill(if is_sel {
                    palette.surface_active
                } else {
                    Color::TRANSPARENT
                })
                .on_press_with(Mods::NONE, move |app: &mut SlatApp, _tx: &mut Tx| {
                    app.omnibar.selected = idx;
                    match &entry_clone {
                        OmnibarEntry::History { url, .. } => app.submit_omnibar(url),
                        OmnibarEntry::Space { id, .. } => {
                            app.omnibar.open = false;
                            app.input_mode = slat_core::InputMode::Normal;
                            app.switch_space_id(*id);
                        }
                        OmnibarEntry::Slat { id, .. } => {
                            app.omnibar.open = false;
                            app.input_mode = slat_core::InputMode::Normal;
                            app.focus_slat(*id);
                        }
                        OmnibarEntry::CommandHint { cmd, .. } => {
                            if !cmd.contains('<') {
                                app.submit_omnibar(cmd);
                            } else {
                                let prefix = cmd.split('<').next().unwrap_or(cmd);
                                app.omnibar.query = rune::TextEdit::new(prefix);
                            }
                        }
                    }
                })
                .child(
                    el().grow(1.0)
                        .min_w(0.0)
                        .clip_x()
                        .child(text(primary).font(body_style).color(palette.fg).truncate()),
                )
                .child(
                    el().max_w(240.0).min_w(0.0).clip_x().child(
                        text(secondary)
                            .font(sub_style)
                            .color(palette.fg_subtle)
                            .truncate(),
                    ),
                ),
        );
    }

    let dialog = col()
        .key("omnibar-dialog")
        .role("dialog")
        .w(560.0)
        .max_w(560.0)
        .max_h(400.0)
        .padding(12.0)
        .gap(8.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(palette.surface)
        .border(1.0, palette.border_focus)
        .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
            app.omnibar.open = false;
            app.input_mode = slat_core::InputMode::Normal;
        })
        .on_key(handle_key)
        .child(input)
        .child(list);

    col()
        .key("omnibar-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pt(68.0)
        .items_center()
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.35,
        })
        .child(dialog)
}
