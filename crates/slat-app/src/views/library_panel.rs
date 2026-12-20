//! Native frosted Rune Library overlay for Bookmarks (`Cmd+Shift+B`) & History (`Cmd+Y`).

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{
    Color, El, Family, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input,
};
use slat_core::{BookmarkRecord, HistoryHit};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryTab {
    #[default]
    Bookmarks,
    History,
}

#[derive(Debug, Clone)]
pub struct LibraryPanelState {
    pub open: bool,
    pub tab: LibraryTab,
    pub query: TextEdit,
    pub selected_folder: Option<String>,
    pub feedback: Option<String>,
}

impl Default for LibraryPanelState {
    fn default() -> Self {
        Self {
            open: false,
            tab: LibraryTab::Bookmarks,
            query: TextEdit::new(""),
            selected_folder: None,
            feedback: None,
        }
    }
}

fn tab_pill(
    key_name: &str,
    label: &str,
    active: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let style = palette.text_style(12.0, if active { 600.0 } else { 500.0 }, Family::Sans);
    el().key(key_name)
        .role("tab")
        .px(10.0)
        .py(5.0)
        .radius(7.0)
        .continuous_corners()
        .shrink_by(0.0)
        .fill(if active { palette.accent } else { palette.well })
        .hover_fill(if active {
            palette.accent
        } else {
            palette.surface_hover
        })
        .press_scale(0.96)
        .on_press(on_press)
        .child(text(label).font(style).color(if active {
            palette.accent_fg
        } else {
            palette.fg_muted
        }))
}

fn action_pill(
    key_name: &str,
    label: &str,
    primary: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let style = palette.text_style(11.0, 600.0, Family::Sans);
    let mut btn = el()
        .key(key_name)
        .role("button")
        .px(8.0)
        .py(4.0)
        .radius(6.0)
        .continuous_corners()
        .shrink_by(0.0)
        .press_scale(0.95)
        .on_press(on_press);
    if primary {
        btn = btn
            .fill(palette.accent)
            .hover_brightness(1.06)
            .press_brightness(0.94);
    } else {
        btn = btn
            .fill(palette.surface)
            .border(1.0, palette.border_subtle)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press);
    }
    btn.child(text(label).font(style).color(if primary {
        palette.accent_fg
    } else {
        palette.fg_muted
    }))
}

fn unique_folders(bookmarks: &[BookmarkRecord]) -> Vec<String> {
    let mut folders = Vec::new();
    for bm in bookmarks {
        if !bm.folder.is_empty() && !folders.contains(&bm.folder) {
            folders.push(bm.folder.clone());
        }
    }
    folders.sort();
    folders
}

fn render_bookmark_row(bm: &BookmarkRecord, palette: &ThemePalette) -> El {
    let title_style = palette.text_style(12.5, 600.0, Family::Sans);
    let mono_style = palette.text_style(10.5, 450.0, Family::Mono);
    let id = bm.id;
    let url_curr = bm.url.clone();
    let url_new = bm.url.clone();
    let display_title = if bm.title.is_empty() {
        bm.url.clone()
    } else {
        bm.title.clone()
    };

    let mut title_row = row().w_full().min_w(0.0).gap(6.0).center_y().child(
        el().grow(1.0).min_w(0.0).clip_x().child(
            text(display_title)
                .font(title_style)
                .color(palette.fg)
                .truncate(),
        ),
    );
    if !bm.folder.is_empty() {
        title_row = title_row.child(
            el().px(6.0)
                .py(1.0)
                .radius(999.0)
                .shrink_by(0.0)
                .fill(palette.well)
                .child(
                    text(bm.folder.clone())
                        .font(mono_style)
                        .color(palette.fg_muted),
                ),
        );
    }

    let info_col = col().grow(1.0).min_w(0.0).gap(3.0).child(title_row).child(
        el().w_full().min_w(0.0).clip_x().child(
            text(bm.url.clone())
                .font(mono_style)
                .color(palette.fg_subtle)
                .truncate(),
        ),
    );

    let actions = row()
        .gap(5.0)
        .center_y()
        .shrink_by(0.0)
        .child(action_pill(
            &format!("library-bm-open-{id}"),
            "Open",
            true,
            palette,
            move |app, _tx| {
                app.close_library();
                app.navigate_focused(&url_curr);
            },
        ))
        .child(action_pill(
            &format!("library-bm-new-{id}"),
            "New Slat",
            false,
            palette,
            move |app, _tx| {
                app.close_library();
                app.open_slat(&url_new);
            },
        ))
        .child(action_pill(
            &format!("library-bm-delete-{id}"),
            "Delete",
            false,
            palette,
            move |app, _tx| app.delete_bookmark(id),
        ));

    row()
        .key(format!("library-bm-row-{id}"))
        .w_full()
        .min_w(0.0)
        .px(12.0)
        .py(9.0)
        .gap(10.0)
        .radius(9.0)
        .continuous_corners()
        .center_y()
        .clip_soft(0.0)
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .child(info_col)
        .child(actions)
}

fn render_history_row(idx: usize, hit: &HistoryHit, palette: &ThemePalette) -> El {
    let title_style = palette.text_style(12.5, 600.0, Family::Sans);
    let mono_style = palette.text_style(10.5, 450.0, Family::Mono);
    let url_curr = hit.url.clone();
    let url_new = hit.url.clone();
    let url_del = hit.url.clone();
    let display_title = if hit.title.is_empty() {
        hit.url.clone()
    } else {
        hit.title.clone()
    };

    let info_col = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .child(
                    el().grow(1.0).min_w(0.0).clip_x().child(
                        text(display_title)
                            .font(title_style)
                            .color(palette.fg)
                            .truncate(),
                    ),
                )
                .child(
                    text(format!("{} visits", hit.visit_count))
                        .font(mono_style)
                        .color(palette.fg_subtle),
                ),
        )
        .child(
            el().w_full().min_w(0.0).clip_x().child(
                text(hit.url.clone())
                    .font(mono_style)
                    .color(palette.fg_subtle)
                    .truncate(),
            ),
        );

    let actions = row()
        .gap(5.0)
        .center_y()
        .shrink_by(0.0)
        .child(action_pill(
            &format!("library-hist-open-{idx}"),
            "Open",
            true,
            palette,
            move |app, _tx| {
                app.close_library();
                app.navigate_focused(&url_curr);
            },
        ))
        .child(action_pill(
            &format!("library-hist-new-{idx}"),
            "New Slat",
            false,
            palette,
            move |app, _tx| {
                app.close_library();
                app.open_slat(&url_new);
            },
        ))
        .child(action_pill(
            &format!("library-hist-delete-{idx}"),
            "Remove",
            false,
            palette,
            move |app, _tx| app.delete_history_entry(&url_del),
        ));

    row()
        .key(format!("library-hist-row-{idx}"))
        .w_full()
        .min_w(0.0)
        .px(12.0)
        .py(9.0)
        .gap(10.0)
        .radius(9.0)
        .continuous_corners()
        .center_y()
        .clip_soft(0.0)
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .child(info_col)
        .child(actions)
}

pub fn view(state: &SlatApp, palette: &ThemePalette, vw: f32, vh: f32) -> El {
    let title_style = palette.text_style(14.5, 650.0, Family::Sans);
    let hint_style = palette.text_style(11.0, 500.0, Family::Mono);
    let input_style = palette.text_style(13.0, 450.0, Family::Sans);
    let empty_style = palette.text_style(12.5, 500.0, Family::Sans);

    let modal_w = (vw - 32.0).clamp(320.0, 680.0);
    let modal_h = (vh - 48.0).clamp(280.0, 560.0);
    let list_max_h = (modal_h - 196.0).clamp(100.0, 340.0);
    let tab = state.library.tab;

    let header = row()
        .key("library-header")
        .w_full()
        .min_w(0.0)
        .center_y()
        .justify_between()
        .gap(10.0)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(text("Library").font(title_style).color(palette.fg))
                .child(tab_pill(
                    "library-tab-bookmarks",
                    &format!("Bookmarks ({})", state.library_bookmarks.len()),
                    tab == LibraryTab::Bookmarks,
                    palette,
                    |app, _tx| app.open_library(LibraryTab::Bookmarks),
                ))
                .child(tab_pill(
                    "library-tab-history",
                    &format!("History ({})", state.library_history.len()),
                    tab == LibraryTab::History,
                    palette,
                    |app, _tx| app.open_library(LibraryTab::History),
                )),
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .shrink_by(0.0)
                .child(chrome::kbd_pill("Esc", palette))
                .child(chrome::close_button(
                    "library-panel-close",
                    palette,
                    |app, _tx| app.close_library(),
                )),
        );

    let placeholder = match tab {
        LibraryTab::Bookmarks => "Search bookmarks by title, URL, or folder...",
        LibraryTab::History => "Search browsing history...",
    };

    let search_input = text_input(&state.library.query, input_style)
        .key("library-search-input")
        .label(match tab {
            LibraryTab::Bookmarks => "Search bookmarks",
            LibraryTab::History => "Search history",
        })
        .w_full()
        .min_w(0.0)
        .h(34.0)
        .px(10.0)
        .radius(8.0)
        .continuous_corners()
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .focus_ring(2.0, 0.0, palette.accent_soft)
        .color(palette.fg)
        .placeholder(placeholder, palette.fg_subtle)
        .caret(palette.accent, palette.accent_soft)
        .single_line()
        .autofocus()
        .on_edit(|app: &mut SlatApp| &mut app.library.query)
        .on_input_change(|app: &mut SlatApp, _tx| {
            app.refresh_library();
        })
        .on_input_key(|app: &mut SlatApp, ev: &KeyEvent, _tx: &mut Tx| {
            if ev.key == Key::Escape {
                app.close_library();
                return true;
            }
            false
        });

    let toolbar = match tab {
        LibraryTab::Bookmarks => {
            let folders = unique_folders(&state.library_bookmarks);
            let mut folder_pills = row()
                .grow(1.0)
                .min_w(0.0)
                .gap(5.0)
                .center_y()
                .clip_x()
                .child(tab_pill(
                    "library-folder-all",
                    "All",
                    state.library.selected_folder.is_none(),
                    palette,
                    |app, _tx| {
                        app.library.selected_folder = None;
                    },
                ));
            for (idx, folder) in folders.into_iter().take(4).enumerate() {
                let active = state.library.selected_folder.as_deref() == Some(folder.as_str());
                let f_clone = folder.clone();
                folder_pills = folder_pills.child(tab_pill(
                    &format!("library-folder-{idx}"),
                    &folder,
                    active,
                    palette,
                    move |app, _tx| {
                        app.library.selected_folder = Some(f_clone.clone());
                    },
                ));
            }
            row()
                .key("library-toolbar")
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .center_y()
                .justify_between()
                .child(folder_pills.key("library-folder-pills"))
                .child(
                    row()
                        .key("library-bm-actions")
                        .gap(5.0)
                        .shrink_by(0.0)
                        .child(action_pill(
                            "library-export-html",
                            "Export HTML",
                            false,
                            palette,
                            |app, _tx| app.export_bookmarks_default(),
                        ))
                        .child(action_pill(
                            "library-import-html",
                            "Import HTML",
                            false,
                            palette,
                            |app, _tx| app.import_bookmarks_default(),
                        )),
                )
        }
        LibraryTab::History => row()
            .key("library-toolbar")
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .center_y()
            .justify_between()
            .child(
                el().key("library-history-hint").child(
                    text("Sorted by FTS5 frecency")
                        .font(hint_style)
                        .color(palette.fg_subtle),
                ),
            )
            .child(action_pill(
                "library-clear-history",
                "Clear History",
                false,
                palette,
                |app, _tx| app.clear_all_history(),
            )),
    };

    let mut list = col()
        .key("library-list")
        .w_full()
        .min_w(0.0)
        .max_h(list_max_h)
        .gap(6.0)
        .scroll(ScrollSpec::default());

    match tab {
        LibraryTab::Bookmarks => {
            let folder_filter = state.library.selected_folder.as_deref();
            let filtered: Vec<&BookmarkRecord> = state
                .library_bookmarks
                .iter()
                .filter(|bm| folder_filter.is_none_or(|f| bm.folder == f))
                .collect();
            if filtered.is_empty() {
                list = list.child(
                    el().w_full().py(24.0).center().child(
                        text("No matching bookmarks. Press Cmd+D to bookmark the focused page.")
                            .font(empty_style)
                            .color(palette.fg_subtle),
                    ),
                );
            } else {
                for bm in filtered {
                    list = list.child(render_bookmark_row(bm, palette));
                }
            }
        }
        LibraryTab::History => {
            if state.library_history.is_empty() {
                list = list.child(
                    el().w_full().py(24.0).center().child(
                        text("No browsing history matches your filter.")
                            .font(empty_style)
                            .color(palette.fg_subtle),
                    ),
                );
            } else {
                for (idx, hit) in state.library_history.iter().enumerate() {
                    list = list.child(render_history_row(idx, hit, palette));
                }
            }
        }
    }

    let mut dialog_col = col()
        .key("library-dialog")
        .role("dialog")
        .w(modal_w)
        .max_w(modal_w)
        .max_h(modal_h)
        .padding(16.0)
        .gap(10.0)
        .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
            app.close_library();
        })
        .on_key(|app: &mut SlatApp, ev: &KeyEvent, _tx: &mut Tx| {
            if ev.key == Key::Escape {
                app.close_library();
                return true;
            }
            false
        })
        .child(header)
        .child(chrome::hairline_h(palette).key("library-hairline"))
        .child(search_input)
        .child(toolbar)
        .child(list);

    if let Some(msg) = &state.library.feedback {
        dialog_col = dialog_col.child(
            el().key("library-feedback")
                .w_full()
                .min_w(0.0)
                .clip_x()
                .child(
                    text(msg.clone())
                        .font(hint_style)
                        .color(palette.accent)
                        .truncate(),
                ),
        );
    }

    let dialog = chrome::apply_modal_surface(dialog_col, palette);
    let _ = Color::TRANSPARENT;

    col()
        .key("library-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(palette.scrim)
        .child(dialog)
}
