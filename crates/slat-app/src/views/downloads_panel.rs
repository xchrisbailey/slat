//! Native Downloads manager modal (`Cmd+Shift+J`, `:downloads`, or top-rail `Downloads` pill).

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{El, Family, ScrollSpec, Tx, col, el, row, text};
use slat_core::{DownloadRecord, DownloadStatus};

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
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

fn status_summary(rec: &DownloadRecord) -> (String, Option<f32>) {
    match rec.status {
        DownloadStatus::InProgress => {
            if let Some(total) = rec.total_bytes
                && total > 0
            {
                let frac = (rec.received_bytes as f32 / total as f32).clamp(0.0, 1.0);
                let pct = (frac * 100.0).round() as u32;
                (
                    format!(
                        "{} of {} ({pct}%)",
                        format_bytes(rec.received_bytes),
                        format_bytes(total)
                    ),
                    Some(frac),
                )
            } else {
                (
                    format!("Downloading ({})", format_bytes(rec.received_bytes)),
                    None,
                )
            }
        }
        DownloadStatus::Completed => {
            let size = rec
                .total_bytes
                .filter(|&t| t > 0)
                .unwrap_or(rec.received_bytes);
            let folder = rec
                .path
                .as_ref()
                .and_then(|p| p.parent())
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Downloads");
            (format!("{} · Saved in {folder}", format_bytes(size)), None)
        }
        DownloadStatus::Canceled => ("Canceled".to_string(), None),
        DownloadStatus::Failed => (
            rec.error
                .clone()
                .unwrap_or_else(|| "Download failed".to_string()),
            None,
        ),
    }
}

pub fn view(state: &SlatApp, palette: &ThemePalette, win_w: f32, win_h: f32) -> El {
    let title_style = palette.title_style(15.0);
    let item_title_style = palette.text_style(12.5, 600.0, Family::Sans);
    let body_style = palette.text_style(11.5, 450.0, Family::Sans);
    let mono_style = palette.text_style(10.5, 450.0, Family::Mono);

    let dialog_w = (win_w - 48.0).clamp(320.0, 680.0);
    let dialog_max_h = (win_h - 88.0).clamp(260.0, 560.0);
    let scroll_max_h = (dialog_max_h - 116.0).max(120.0);

    let header = row()
        .key("downloads-panel-header")
        .w_full()
        .min_w(0.0)
        .px(18.0)
        .py(13.0)
        .gap(8.0)
        .center_y()
        .child(
            el().grow(1.0).min_w(0.0).clip_x().child(
                text("Downloads")
                    .font(title_style)
                    .color(palette.fg)
                    .truncate(),
            ),
        )
        .child(chrome::kbd_pill("Cmd+Shift+J", palette))
        .child(chrome::close_button(
            "downloads-panel-close",
            palette,
            |app, _tx| app.close_downloads_panel(),
        ));

    let mut list = col()
        .key("downloads-list")
        .w_full()
        .min_w(0.0)
        .max_h(scroll_max_h)
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .scroll(ScrollSpec::default());

    if state.download_history.is_empty() {
        list = list.child(
            el().key("downloads-empty-state")
                .w_full()
                .padding(20.0)
                .radius(10.0)
                .continuous_corners()
                .fill(palette.card_bg)
                .border(1.0, palette.border_subtle)
                .center()
                .child(
                    text("No downloads yet. Files saved from pages appear here.")
                        .font(body_style)
                        .color(palette.fg_muted),
                ),
        );
    } else {
        for rec in &state.download_history {
            let id = rec.download_id;
            let (summary, frac_opt) = status_summary(rec);
            let status_color = match rec.status {
                DownloadStatus::InProgress => palette.accent,
                DownloadStatus::Completed => palette.success,
                DownloadStatus::Canceled => palette.fg_subtle,
                DownloadStatus::Failed => palette.danger,
            };

            let mut info_col = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(6.0)
                        .center_y()
                        .child(chrome::status_dot(status_color, 6.0))
                        .child(
                            el().grow(1.0).min_w(0.0).clip_x().child(
                                text(rec.filename.clone())
                                    .font(item_title_style)
                                    .color(palette.fg)
                                    .truncate(),
                            ),
                        ),
                )
                .child(
                    el().w_full().min_w(0.0).clip_x().child(
                        text(summary)
                            .font(mono_style)
                            .color(if rec.status == DownloadStatus::Failed {
                                palette.danger
                            } else {
                                palette.fg_muted
                            })
                            .truncate(),
                    ),
                )
                .child(
                    el().w_full().min_w(0.0).clip_x().child(
                        text(rec.url.clone())
                            .font(mono_style)
                            .color(palette.fg_subtle)
                            .truncate(),
                    ),
                );

            if let Some(frac) = frac_opt {
                let bar_w = (220.0 * frac).max(6.0);
                info_col = info_col.child(
                    el().w_full()
                        .min_w(0.0)
                        .h(3.0)
                        .radius(999.0)
                        .clip_x()
                        .fill(palette.well)
                        .child(el().w(bar_w).h(3.0).radius(999.0).fill(palette.accent)),
                );
            }

            let mut actions = row().gap(5.0).center_y().shrink_by(0.0);
            match rec.status {
                DownloadStatus::InProgress => {
                    actions = actions.child(action_pill(
                        &format!("download-cancel-{id}"),
                        "Cancel",
                        false,
                        palette,
                        move |app, _tx| app.cancel_download(id),
                    ));
                }
                DownloadStatus::Completed => {
                    actions = actions
                        .child(action_pill(
                            &format!("download-open-{id}"),
                            "Open",
                            true,
                            palette,
                            move |app, _tx| app.open_download_file(id),
                        ))
                        .child(action_pill(
                            &format!("download-reveal-{id}"),
                            "Reveal",
                            false,
                            palette,
                            move |app, _tx| app.reveal_download_in_finder(id),
                        ));
                }
                DownloadStatus::Failed | DownloadStatus::Canceled => {
                    actions = actions.child(action_pill(
                        &format!("download-retry-{id}"),
                        "Retry",
                        true,
                        palette,
                        move |app, _tx| app.retry_download(id),
                    ));
                }
            }

            let url_copy = rec.url.clone();
            actions = actions
                .child(action_pill(
                    &format!("download-copy-{id}"),
                    "Copy URL",
                    false,
                    palette,
                    move |app, tx| {
                        tx.copy(&url_copy);
                        app.last_clipboard_copy = Some(url_copy.clone());
                        app.status_notice = Some("Copied download URL".to_string());
                    },
                ))
                .child(chrome::close_button(
                    &format!("download-remove-{id}"),
                    palette,
                    move |app, _tx| app.remove_download_record(id),
                ));

            let card = col()
                .key(format!("download-row-{id}"))
                .w_full()
                .min_w(0.0)
                .padding(11.0)
                .gap(8.0)
                .radius(10.0)
                .continuous_corners()
                .fill(palette.card_bg)
                .border(1.0, palette.border_subtle)
                .child(info_col)
                .child(row().w_full().min_w(0.0).child(actions));

            list = list.child(card);
        }
    }

    let has_finished = state
        .download_history
        .iter()
        .any(|d| d.status != DownloadStatus::InProgress);

    let mut footer = row()
        .key("downloads-panel-footer")
        .w_full()
        .min_w(0.0)
        .px(18.0)
        .py(10.0)
        .gap(8.0)
        .center_y()
        .child(
            el().grow(1.0).min_w(0.0).clip_x().child(
                text(format!(
                    "{} saved items · ~/Downloads",
                    state.download_history.len()
                ))
                .font(mono_style)
                .color(palette.fg_subtle)
                .truncate(),
            ),
        );

    if has_finished {
        footer = footer.child(action_pill(
            "downloads-clear-completed",
            "Clear Finished",
            false,
            palette,
            |app, _tx| app.clear_completed_downloads(),
        ));
    }

    let dialog = chrome::apply_modal_surface(
        col()
            .key("downloads-panel-dialog")
            .role("dialog")
            .w(dialog_w)
            .max_w(dialog_w)
            .max_h(dialog_max_h)
            .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
                app.close_downloads_panel();
            })
            .child(header)
            .child(chrome::hairline_h(palette))
            .child(list)
            .child(chrome::hairline_h(palette))
            .child(footer),
        palette,
    );

    col()
        .key("downloads-panel-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(palette.scrim)
        .child(dialog)
}
