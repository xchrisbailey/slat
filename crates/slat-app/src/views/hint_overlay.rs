//! Native Rune Hint mode overlay (`f` / `F`) rendered over the focused Slat's `NativeSurface`.

use crate::state::{SLAT_HEADER_HEIGHT, SlatApp};
use crate::theme::ThemePalette;
use rune::{El, Family, Shadow, el, oklcha, row, text};
use slat_core::SlatRect;

/// Renders matched and candidate home-row hint badges clamped within the focused Slat's bounds.
pub fn view(state: &SlatApp, palette: &ThemePalette, focused_rect: SlatRect) -> El {
    let Some(ref session) = state.hint_session else {
        return el().key("hint-overlay-empty");
    };

    let hint_style = palette.text_style(11.0, 700.0, Family::Mono);
    let surface_top = focused_rect.y + SLAT_HEADER_HEIGHT;
    let surface_h = (focused_rect.height - SLAT_HEADER_HEIGHT).max(24.0);
    let surface_w = focused_rect.width.max(32.0);
    let badge_shadow = Shadow {
        x: 0.0,
        y: 1.0,
        blur: 4.0,
        spread: 0.0,
        color: oklcha(0.0, 0.0, 0.0, 0.28),
        inset: false,
    };

    let mut overlay = el()
        .key("hint-overlay")
        .pin(Some(focused_rect.x), Some(surface_top), None, None)
        .size(surface_w, surface_h)
        .clip_soft(0.0);

    for (entry, matched_len) in session.visible_entries() {
        let label = &entry.label;
        let est_w = (label.len() as f32 * 8.0 + 12.0).max(22.0);
        let est_h = 20.0_f32;
        let max_x = (surface_w - est_w - 2.0).max(0.0);
        let max_y = (surface_h - est_h - 2.0).max(0.0);
        let x = entry.target.x.clamp(2.0, max_x);
        let y = entry.target.y.clamp(2.0, max_y);

        let (matched, rest) = label.split_at(matched_len.min(label.len()));
        let mut badge = row()
            .key(format!("hint-badge-{}", entry.target.id))
            .pin(Some(x), Some(y), None, None)
            .h(est_h)
            .px(5.0)
            .radius(5.0)
            .continuous_corners()
            .center_y()
            .fill(palette.hint_bg)
            .border(1.0, palette.hint_border)
            .box_shadow(badge_shadow);
        if let Some(glow) = palette.hint_glow {
            badge = badge.box_shadow(Shadow {
                x: 0.0,
                y: 0.0,
                blur: 10.0,
                spread: 0.0,
                color: glow,
                inset: false,
            });
        }

        if !matched.is_empty() {
            badge = badge.child(
                text(matched.to_string())
                    .font(hint_style)
                    .color(palette.hint_matched),
            );
        }
        if !rest.is_empty() {
            badge = badge.child(
                text(rest.to_string())
                    .font(hint_style)
                    .color(palette.hint_fg),
            );
        }
        overlay = overlay.child(badge);
    }

    overlay
}
