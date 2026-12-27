//! Floating Omnibar (`Cmd+L`, `o`, `O`, `Cmd+K`) with URL/search, FTS5 history, Spaces, and `:commands`.

use crate::state::{OmnibarMode, SlatApp};
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{Color, El, Family, Key, KeyEvent, ScrollSpec, Tx, col, el, row, text, text_input};

#[derive(Debug, Clone)]
pub enum OmnibarEntry {
    Bookmark {
        title: String,
        url: String,
        folder: String,
    },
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
            (":space delete", "Delete active Space"),
            (
                ":space container <shared|name>",
                "Set Space cookie container",
            ),
            (":spaces", "Open Space management panel"),
            (":tile", "Switch active Space to Tile mode"),
            (":strip", "Switch active Space to Strip mode"),
            (":overview", "Zoom out Space Overview grid"),
            (":shield", "Toggle adblock shield for current site"),
            (":update-filters", "Reload local filter lists"),
            (
                ":theme <classic|neo-tokyo|macos|studio|aurora|light|dark|system>",
                "Switch UI theme preset or light/dark mode",
            ),
            (
                ":rail <top|left>",
                "Switch Space rail between Top and Left sidebar",
            ),
            (":sidebar", "Collapse or expand Left Space sidebar"),
            (":downloads", "Open Downloads manager"),
            (":devtools", "Toggle DevTools for focused Slat"),
            (
                ":bookmark [folder]",
                "Toggle or save bookmark for focused page",
            ),
            (":bookmarks", "Open Bookmarks manager"),
            (":history", "Open browsing History manager"),
            (":settings", "Open Slat settings panel"),
            (":update", "Check for or install Slat updates"),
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

    for bm in &state.omnibar.bookmark_hits {
        out.push(OmnibarEntry::Bookmark {
            title: bm.title.clone(),
            url: bm.url.clone(),
            folder: bm.folder.clone(),
        });
    }

    for hit in &state.omnibar.history_hits {
        if state.omnibar.bookmark_hits.iter().any(|b| b.url == hit.url) {
            continue;
        }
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
            OmnibarEntry::Bookmark { url, .. } | OmnibarEntry::History { url, .. } => {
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
    let input_style = palette.text_style(14.5, 450.0, Family::Sans);
    let body_style = palette.text_style(13.0, 500.0, Family::Sans);
    let sub_style = palette.text_style(11.0, 450.0, Family::Mono);
    let tag_style = palette.text_style(10.0, 600.0, Family::Sans);

    let placeholder = match state.omnibar.mode {
        OmnibarMode::NavigateCurrent => "Enter URL, search, or :command...",
        OmnibarMode::NavigateNewSlat => "Open URL or search in new Slat...",
        OmnibarMode::SpaceSwitcher => "Switch Space, Slat, or run :command...",
    };

    let input = text_input(&state.omnibar.query, input_style)
        .key("omnibar-input")
        .label("Omnibar")
        .w_full()
        .px(12.0)
        .py(10.0)
        .radius(9.0)
        .continuous_corners()
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .focus_ring(2.0, 0.0, palette.accent_soft)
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
    let has_entries = !entries.is_empty();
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
        let (kind_tag, primary, secondary) = match &entry {
            OmnibarEntry::Bookmark { title, url, folder } => (
                "Bookmark",
                title.clone(),
                if folder.is_empty() {
                    url.clone()
                } else {
                    format!("{folder} · {url}")
                },
            ),
            OmnibarEntry::History { title, url } => ("History", title.clone(), url.clone()),
            OmnibarEntry::Space { name, count, .. } => {
                ("Space", name.clone(), format!("{count} slats"))
            }
            OmnibarEntry::Slat { title, url, .. } => ("Slat", title.clone(), url.clone()),
            OmnibarEntry::CommandHint { cmd, desc } => {
                ("Cmd", (*cmd).to_string(), (*desc).to_string())
            }
        };

        let entry_clone = entry.clone();
        let mut item = row()
            .key(format!("omnibar-item-{idx}"))
            .role("option")
            .w_full()
            .min_w(0.0)
            .px(10.0)
            .py(7.0)
            .gap(8.0)
            .radius(8.0)
            .continuous_corners()
            .center_y()
            .clip_soft(0.0)
            .press_scale(0.99);

        if is_sel {
            item = item.fill(palette.surface_active);
        } else {
            item = item
                .fill(Color::TRANSPARENT)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press);
        }

        list = list.child(
            item.on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                app.omnibar.selected = idx;
                match &entry_clone {
                    OmnibarEntry::Bookmark { url, .. } | OmnibarEntry::History { url, .. } => {
                        app.submit_omnibar(url)
                    }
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
                el().px(6.0)
                    .py(2.0)
                    .radius(999.0)
                    .shrink_by(0.0)
                    .fill(if is_sel {
                        palette.pill_bg
                    } else {
                        palette.well
                    })
                    .child(text(kind_tag).font(tag_style).color(if is_sel {
                        palette.pill_fg
                    } else {
                        palette.fg_subtle
                    })),
            )
            .child(
                el().grow(1.0)
                    .min_w(0.0)
                    .clip_x()
                    .child(text(primary).font(body_style).color(palette.fg).truncate()),
            )
            .child(
                el().max_w(220.0).min_w(0.0).clip_x().child(
                    text(secondary)
                        .font(sub_style)
                        .color(palette.fg_subtle)
                        .truncate(),
                ),
            ),
        );
    }

    let q_is_cmd = state.omnibar.query.text.trim().starts_with(':');
    let quick_chips = row()
        .key("omnibar-mode-chips")
        .w_full()
        .min_w(0.0)
        .gap(5.0)
        .center_y()
        .child(
            el().key("omnibar-chip-all")
                .role("button")
                .px(8.0)
                .py(2.5)
                .radius(999.0)
                .shrink_by(0.0)
                .fill(
                    if !q_is_cmd && state.omnibar.mode != OmnibarMode::SpaceSwitcher {
                        palette.pill_bg
                    } else {
                        palette.well
                    },
                )
                .hover_fill(palette.surface_hover)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.omnibar.mode = OmnibarMode::NavigateCurrent;
                    if app.omnibar.query.text.trim().starts_with(':') {
                        app.omnibar.query = rune::TextEdit::new("");
                    }
                    app.omnibar.selected = 0;
                    app.refresh_omnibar_hits();
                })
                .child(text("All").font(tag_style).color(
                    if !q_is_cmd && state.omnibar.mode != OmnibarMode::SpaceSwitcher {
                        palette.pill_fg
                    } else {
                        palette.fg_muted
                    },
                )),
        )
        .child(
            el().key("omnibar-chip-spaces")
                .role("button")
                .px(8.0)
                .py(2.5)
                .radius(999.0)
                .shrink_by(0.0)
                .fill(
                    if !q_is_cmd && state.omnibar.mode == OmnibarMode::SpaceSwitcher {
                        palette.pill_bg
                    } else {
                        palette.well
                    },
                )
                .hover_fill(palette.surface_hover)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.omnibar.mode = OmnibarMode::SpaceSwitcher;
                    if app.omnibar.query.text.trim().starts_with(':') {
                        app.omnibar.query = rune::TextEdit::new("");
                    }
                    app.omnibar.selected = 0;
                    app.refresh_omnibar_hits();
                })
                .child(text("Spaces & Slats").font(tag_style).color(
                    if !q_is_cmd && state.omnibar.mode == OmnibarMode::SpaceSwitcher {
                        palette.pill_fg
                    } else {
                        palette.fg_muted
                    },
                )),
        )
        .child(
            el().key("omnibar-chip-commands")
                .role("button")
                .px(8.0)
                .py(2.5)
                .radius(999.0)
                .shrink_by(0.0)
                .fill(if q_is_cmd {
                    palette.pill_bg
                } else {
                    palette.well
                })
                .hover_fill(palette.surface_hover)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.omnibar.query = rune::TextEdit::new(":");
                    app.omnibar.selected = 0;
                })
                .child(text("Commands").font(tag_style).color(if q_is_cmd {
                    palette.pill_fg
                } else {
                    palette.fg_muted
                })),
        )
        .child(el().grow(1.0).min_w(0.0))
        .child(chrome::kbd_pill("↵", palette))
        .child(chrome::kbd_pill("esc", palette));

    let mut dialog_col = col()
        .key("omnibar-dialog")
        .role("dialog")
        .w(580.0)
        .max_w(580.0)
        .max_h(440.0)
        .padding(12.0)
        .gap(8.0)
        .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
            app.omnibar.open = false;
            app.input_mode = slat_core::InputMode::Normal;
        })
        .on_key(handle_key)
        .child(input)
        .child(quick_chips);

    if has_entries {
        dialog_col = dialog_col.child(chrome::hairline_h(palette));
    }
    dialog_col = dialog_col.child(list);

    let dialog = chrome::apply_modal_surface(dialog_col, palette);

    col()
        .key("omnibar-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pt(72.0)
        .items_center()
        .fill(palette.scrim)
        .child(dialog)
}
