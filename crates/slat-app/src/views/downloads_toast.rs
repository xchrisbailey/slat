//! Bottom-right downloads toast saving to `~/Downloads`.

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use rune::{El, Family, Mods, TextStyle, Tx, col, el, row, text};

pub fn view(state: &SlatApp, palette: &ThemePalette) -> El {
    let title_style = TextStyle::new(12.0, 550.0).family(Family::Sans);
    let sub_style = TextStyle::new(11.0, 450.0).family(Family::Mono);

    let mut stack = col()
        .key("downloads-toast-stack")
        .pin(None, None, Some(14.0), Some(14.0))
        .w(280.0)
        .max_w(280.0)
        .gap(6.0);

    for item in state.downloads.iter().rev().take(3) {
        let id = item.download_id;
        let status_label = if item.done {
            if item.success {
                "Saved to ~/Downloads".to_string()
            } else {
                item.error
                    .clone()
                    .unwrap_or_else(|| "Download failed".to_string())
            }
        } else if let Some(total) = item.total_bytes
            && total > 0
        {
            let pct = (item.received_bytes.saturating_mul(100) / total).min(100);
            format!("{pct}%")
        } else {
            format!("{} B", item.received_bytes)
        };

        stack = stack.child(
            row()
                .key(format!("download-toast-{id}"))
                .w_full()
                .min_w(0.0)
                .px(10.0)
                .py(8.0)
                .gap(8.0)
                .radius(8.0)
                .center_y()
                .clip_soft(0.0)
                .fill(palette.surface)
                .border(1.0, palette.border)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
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
                        ),
                )
                .child(
                    el().key(format!("download-dismiss-{id}"))
                        .role("button")
                        .px(5.0)
                        .py(2.0)
                        .shrink_by(0.0)
                        .on_press_with(Mods::NONE, move |app: &mut SlatApp, _tx: &mut Tx| {
                            app.downloads.retain(|d| d.download_id != id);
                        })
                        .child(text("×").font(title_style).color(palette.fg_subtle)),
                ),
        );
    }

    stack
}
