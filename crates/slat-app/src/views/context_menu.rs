//! Native frosted Rune right-click context menu popover for web Slats.

use crate::state::{SPACE_RAIL_HEIGHT, SlatApp};
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{Color, El, Family, ScrollSpec, Transition, Tx, col, el, row, text};
use slat_core::SlatId;
use slat_ipc::{ContextMenuContext, EditCommand};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextMenuAction {
    OpenLinkNewSlat(String),
    CopyText(String),
    OpenImageNewSlat(String),
    CopyImageUrl(String),
    Edit(EditCommand),
    SearchSelection(String),
    AutofillDeadbolt,
    GoBack,
    GoForward,
    Reload,
    CopyPageUrl(String),
    InspectElement { x: i32, y: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextMenuItem {
    pub key: String,
    pub label: String,
    pub shortcut: Option<&'static str>,
    pub action: ContextMenuAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextMenuEntry {
    Item(ContextMenuItem),
    Separator,
}

#[derive(Debug, Clone, Default)]
pub struct ContextMenuState {
    pub open: bool,
    pub slat_id: Option<SlatId>,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub entries: Vec<ContextMenuEntry>,
    pub selected: usize,
}

fn push_section(out: &mut Vec<ContextMenuEntry>, items: Vec<ContextMenuItem>) {
    if items.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push(ContextMenuEntry::Separator);
    }
    for item in items {
        out.push(ContextMenuEntry::Item(item));
    }
}

fn truncate_chars(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in trimmed.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            return out;
        }
        out.push(ch);
    }
    out
}

/// Builds context menu sections for a CEF right-click context snapshot.
pub fn build_entries(
    ctx: &ContextMenuContext,
    page_fallback_url: Option<&str>,
) -> Vec<ContextMenuEntry> {
    let mut out = Vec::new();

    if let Some(link) = ctx
        .link_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        push_section(
            &mut out,
            vec![
                ContextMenuItem {
                    key: "open-link".to_string(),
                    label: "Open Link in New Slat".to_string(),
                    shortcut: None,
                    action: ContextMenuAction::OpenLinkNewSlat(link.to_string()),
                },
                ContextMenuItem {
                    key: "copy-link".to_string(),
                    label: "Copy Link Address".to_string(),
                    shortcut: None,
                    action: ContextMenuAction::CopyText(link.to_string()),
                },
            ],
        );
    }

    if ctx.has_image
        && let Some(src) = ctx
            .src_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        push_section(
            &mut out,
            vec![
                ContextMenuItem {
                    key: "open-image".to_string(),
                    label: "Open Image in New Slat".to_string(),
                    shortcut: None,
                    action: ContextMenuAction::OpenImageNewSlat(src.to_string()),
                },
                ContextMenuItem {
                    key: "copy-image".to_string(),
                    label: "Copy Image Address".to_string(),
                    shortcut: None,
                    action: ContextMenuAction::CopyImageUrl(src.to_string()),
                },
            ],
        );
    }

    let sel_text = ctx
        .selection_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if ctx.is_editable {
        let mut items = vec![ContextMenuItem {
            key: "cut".to_string(),
            label: "Cut".to_string(),
            shortcut: Some("Cmd+X"),
            action: ContextMenuAction::Edit(EditCommand::Cut),
        }];
        if sel_text.is_some() {
            items.push(ContextMenuItem {
                key: "copy".to_string(),
                label: "Copy".to_string(),
                shortcut: Some("Cmd+C"),
                action: ContextMenuAction::Edit(EditCommand::Copy),
            });
        }
        items.push(ContextMenuItem {
            key: "paste".to_string(),
            label: "Paste".to_string(),
            shortcut: Some("Cmd+V"),
            action: ContextMenuAction::Edit(EditCommand::Paste),
        });
        items.push(ContextMenuItem {
            key: "select-all".to_string(),
            label: "Select All".to_string(),
            shortcut: Some("Cmd+A"),
            action: ContextMenuAction::Edit(EditCommand::SelectAll),
        });
        items.push(ContextMenuItem {
            key: "deadbolt".to_string(),
            label: "Autofill with Deadbolt".to_string(),
            shortcut: Some("Cmd+Shift+P"),
            action: ContextMenuAction::AutofillDeadbolt,
        });
        push_section(&mut out, items);
    } else if let Some(sel) = sel_text {
        let preview = truncate_chars(sel, 20);
        push_section(
            &mut out,
            vec![
                ContextMenuItem {
                    key: "copy-selection".to_string(),
                    label: "Copy".to_string(),
                    shortcut: Some("Cmd+C"),
                    action: ContextMenuAction::CopyText(sel.to_string()),
                },
                ContextMenuItem {
                    key: "search-selection".to_string(),
                    label: format!("Search \"{preview}\""),
                    shortcut: None,
                    action: ContextMenuAction::SearchSelection(sel.to_string()),
                },
            ],
        );
    }

    let mut page_items = Vec::new();
    if ctx.can_go_back {
        page_items.push(ContextMenuItem {
            key: "back".to_string(),
            label: "Back".to_string(),
            shortcut: Some("H"),
            action: ContextMenuAction::GoBack,
        });
    }
    if ctx.can_go_forward {
        page_items.push(ContextMenuItem {
            key: "forward".to_string(),
            label: "Forward".to_string(),
            shortcut: Some("L"),
            action: ContextMenuAction::GoForward,
        });
    }
    page_items.push(ContextMenuItem {
        key: "reload".to_string(),
        label: "Reload".to_string(),
        shortcut: Some("Cmd+R"),
        action: ContextMenuAction::Reload,
    });
    let page_url = ctx
        .page_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| page_fallback_url.map(str::trim).filter(|s| !s.is_empty()));
    if let Some(url) = page_url {
        page_items.push(ContextMenuItem {
            key: "copy-page-url".to_string(),
            label: "Copy Page URL".to_string(),
            shortcut: Some("yy"),
            action: ContextMenuAction::CopyPageUrl(url.to_string()),
        });
    }
    push_section(&mut out, page_items);

    push_section(
        &mut out,
        vec![ContextMenuItem {
            key: "inspect".to_string(),
            label: "Inspect Element".to_string(),
            shortcut: Some("Cmd+Shift+I"),
            action: ContextMenuAction::InspectElement {
                x: ctx.x.round() as i32,
                y: ctx.y.round() as i32,
            },
        }],
    );

    out
}

/// Returns actionable menu items count for keyboard navigation.
pub fn actionable_count(entries: &[ContextMenuEntry]) -> usize {
    entries
        .iter()
        .filter(|e| matches!(e, ContextMenuEntry::Item(_)))
        .count()
}

/// Returns the `ordinal`-th actionable menu item.
pub fn nth_actionable(entries: &[ContextMenuEntry], ordinal: usize) -> Option<&ContextMenuItem> {
    entries
        .iter()
        .filter_map(|e| match e {
            ContextMenuEntry::Item(item) => Some(item),
            ContextMenuEntry::Separator => None,
        })
        .nth(ordinal)
}

pub fn view(state: &SlatApp, palette: &ThemePalette, win_w: f32, win_h: f32) -> El {
    let item_style = palette.text_style(12.0, 500.0, Family::Sans);
    let shortcut_style = palette.text_style(10.5, 500.0, Family::Mono);

    let menu = &state.context_menu;
    let menu_w = 232.0_f32;
    let item_count = actionable_count(&menu.entries);
    let sep_count = menu.entries.len().saturating_sub(item_count);
    let est_h = (14.0 + item_count as f32 * 29.0 + sep_count as f32 * 9.0)
        .min((win_h - SPACE_RAIL_HEIGHT - 16.0).max(120.0));

    let left = menu.anchor_x.clamp(8.0, (win_w - menu_w - 8.0).max(8.0));
    let min_top = SPACE_RAIL_HEIGHT + 4.0;
    let max_top = (win_h - est_h - 8.0).max(min_top);
    let top = menu.anchor_y.clamp(min_top, max_top);

    let mut list = col()
        .key("context-menu-list")
        .role("menu")
        .w_full()
        .min_w(0.0)
        .max_h((win_h - SPACE_RAIL_HEIGHT - 20.0).max(120.0))
        .gap(2.0)
        .scroll(ScrollSpec::default());

    let selected = menu.selected.min(item_count.saturating_sub(1));
    let mut item_ordinal = 0_usize;

    for (entry_idx, entry) in menu.entries.iter().enumerate() {
        match entry {
            ContextMenuEntry::Separator => {
                list = list.child(
                    el().key(format!("ctx-menu-sep-{entry_idx}"))
                        .w_full()
                        .py(3.0)
                        .child(chrome::hairline_h(palette)),
                );
            }
            ContextMenuEntry::Item(item) => {
                let ord = item_ordinal;
                item_ordinal += 1;
                let is_sel = ord == selected;
                let action = item.action.clone();
                let mut btn = row()
                    .key(format!("ctx-menu-item-{}", item.key))
                    .role("menuitem")
                    .w_full()
                    .min_w(0.0)
                    .px(9.0)
                    .py(5.5)
                    .gap(8.0)
                    .radius(7.0)
                    .continuous_corners()
                    .center_y()
                    .press_scale(0.99)
                    .on_press(move |app: &mut SlatApp, tx: &mut Tx| {
                        app.execute_context_menu_action(action.clone(), Some(tx));
                    });
                if is_sel {
                    btn = btn.fill(palette.surface_active);
                } else {
                    btn = btn
                        .fill(Color::TRANSPARENT)
                        .hover_fill(palette.surface_hover)
                        .press_fill(palette.surface_press);
                }
                btn = btn.child(
                    el().grow(1.0).min_w(0.0).clip_x().child(
                        text(item.label.clone())
                            .font(item_style)
                            .color(palette.fg)
                            .truncate(),
                    ),
                );
                if let Some(sc) = item.shortcut {
                    btn = btn.child(text(sc).font(shortcut_style).color(palette.fg_subtle));
                }
                list = list.child(btn);
            }
        }
    }

    let popover = chrome::apply_floating_surface(
        col()
            .key("context-menu-popover")
            .pin(Some(left), Some(top), None, None)
            .w(menu_w)
            .max_w(menu_w)
            .padding(6.0)
            .transition(Transition::scale(0.97))
            .child(list),
        palette,
        10.0,
    );

    el().key("context-menu-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::TRANSPARENT)
        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
            app.close_context_menu();
        })
        .child(popover)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use tear_pbt::r#gen as pbt_gen;
    use tear_pbt::prelude::*;

    #[test]
    fn context_menu_entries_invariants_pbt() {
        let opt_url = pbt_gen::one_of([
            pbt_gen::constant(None),
            pbt_gen::constant(Some("  ".to_string())),
            pbt_gen::constant(Some("https://example.org/item".to_string())),
        ]);
        let opt_sel = pbt_gen::one_of([
            pbt_gen::constant(None),
            pbt_gen::constant(Some("  hello world  ".to_string())),
            pbt_gen::constant(Some(
                "a_very_long_selection_string_over_twenty_chars".to_string(),
            )),
        ]);

        property(
            pbt_gen::tuple((
                pbt_gen::tuple((opt_url.clone(), opt_url.clone(), pbt_gen::bool(), opt_sel)),
                pbt_gen::tuple((
                    pbt_gen::bool(),
                    opt_url.clone(),
                    pbt_gen::bool(),
                    pbt_gen::bool(),
                    opt_url,
                )),
            )),
            |_cx,
             (
                (link_url, src_url, has_image, selection_text),
                (is_editable, page_url, can_go_back, can_go_forward, fallback_url),
            )| {
                let ctx = ContextMenuContext {
                    slat_id: SlatId(1),
                    x: 42.0,
                    y: 84.0,
                    link_url,
                    src_url,
                    has_image,
                    selection_text,
                    is_editable,
                    page_url,
                    frame_url: None,
                    can_go_back,
                    can_go_forward,
                };
                let entries = build_entries(&ctx, fallback_url.as_deref());
                prop_assert!(!entries.is_empty());
                prop_assert!(!matches!(
                    entries.first(),
                    Some(ContextMenuEntry::Separator)
                ));
                prop_assert!(!matches!(entries.last(), Some(ContextMenuEntry::Separator)));

                for win in entries.windows(2) {
                    prop_assert!(
                        !(matches!(win[0], ContextMenuEntry::Separator)
                            && matches!(win[1], ContextMenuEntry::Separator))
                    );
                }

                let mut keys = HashSet::new();
                for entry in &entries {
                    if let ContextMenuEntry::Item(item) = entry {
                        prop_assert!(keys.insert(item.key.clone()));
                    }
                }
                prop_assert!(keys.contains("reload"));
                prop_assert!(keys.contains("inspect"));

                let count = actionable_count(&entries);
                prop_assert!(count >= 2);
                for idx in 0..count {
                    prop_assert!(nth_actionable(&entries, idx).is_some());
                }
                prop_assert!(nth_actionable(&entries, count).is_none());
            },
        )
        .check();
    }
}
