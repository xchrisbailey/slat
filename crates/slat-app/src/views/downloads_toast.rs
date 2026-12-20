//! Bottom-right downloads toast saving to `~/Downloads`.

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{Color, El, Family, Transition, Tx, col, el, row, text};

pub fn view(state: &SlatApp, palette: &ThemePalette) -> El {
    let title_style = palette.text_style(12.0, 550.0, Family::Sans);
    let sub_style = palette.text_style(11.0, 450.0, Family::Mono);

    let mut stack = col()
        .key("downloads-toast-stack")
        .pin(None, None, Some(14.0), Some(14.0))
        .w(292.0)
        .max_w(292.0)
        .gap(8.0);

    for item in state.downloads.iter().rev().take(3) {
        let id = item.download_id;
        let progress_fraction = if !item.done
            && let Some(total) = item.total_bytes
            && total > 0
        {
            Some((item.received_bytes as f32 / total as f32).clamp(0.0, 1.0))
        } else {
            None
        };

        let status_label = if item.done {
            if item.success {
                "Saved to ~/Downloads".to_string()
            } else {
                item.error
                    .clone()
                    .unwrap_or_else(|| "Download failed".to_string())
            }
        } else if let Some(frac) = progress_fraction {
            let pct = (frac * 100.0).round().clamp(0.0, 100.0) as u32;
            format!("{pct}%")
        } else {
            format!("{} B", item.received_bytes)
        };

        let mut info_col = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(3.0)
            .child(
                text(item.filename.clone())
                    .font(title_style)
                    .color(palette.fg)
                    .truncate(),
            )
            .child(
                text(status_label)
                    .font(sub_style)
                    .color(if item.done && !item.success {
                        palette.danger
                    } else {
                        palette.fg_muted
                    })
                    .truncate(),
            );

        if let Some(frac) = progress_fraction {
            let bar_w = (224.0 * frac).max(6.0);
            info_col = info_col.child(
                el().w_full()
                    .h(3.0)
                    .radius(999.0)
                    .fill(palette.well)
                    .child(el().w(bar_w).h(3.0).radius(999.0).fill(palette.accent)),
            );
        }

        let mut footer_controls = row().gap(4.0).center_y().shrink_by(0.0);
        if item.done && item.success {
            let rev_style = palette.text_style(10.5, 600.0, Family::Sans);
            footer_controls = footer_controls.child(
                el().key(format!("download-toast-reveal-{id}"))
                    .role("button")
                    .px(6.0)
                    .py(2.5)
                    .radius(5.0)
                    .continuous_corners()
                    .shrink_by(0.0)
                    .fill(Color::TRANSPARENT)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press)
                    .press_scale(0.95)
                    .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                        app.reveal_download_in_finder(id);
                    })
                    .child(text("Reveal").font(rev_style).color(palette.accent)),
            );
        }
        footer_controls = footer_controls.child(chrome::close_button(
            &format!("download-dismiss-{id}"),
            palette,
            move |app, _tx| {
                app.downloads.retain(|d| d.download_id != id);
            },
        ));

        let toast = chrome::apply_floating_surface(
            row()
                .key(format!("download-toast-{id}"))
                .w_full()
                .min_w(0.0)
                .px(12.0)
                .py(10.0)
                .gap(8.0)
                .center_y()
                .clip_soft(0.0)
                .transition(Transition::offset(0.0, 8.0))
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.open_downloads_panel();
                })
                .child(info_col)
                .child(footer_controls),
            palette,
            12.0,
        );
        stack = stack.child(toast);
    }

    stack
}
