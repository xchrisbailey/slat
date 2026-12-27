//! Shared macOS-native glass surfaces, hairlines, close buttons, status dots, and keycaps.

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use rune::{BackdropBlur, Color, El, Family, Transition, Tx, el, text};
use slat_core::InputMode;
use std::borrow::Cow;

/// Fast-path host extractor for display in chrome headers, sidebars, and overview cards.
/// Avoids full WHATWG `url::Url::parse` and heap allocation for standard ASCII `http(s)://` URLs.
pub fn url_host(raw_url: &str) -> Cow<'_, str> {
    let bytes = raw_url.as_bytes();
    let scheme_len = if bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://") {
        8
    } else if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://") {
        7
    } else {
        return url::Url::parse(raw_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .map(Cow::Owned)
            .unwrap_or(Cow::Borrowed(""));
    };

    let rest = &raw_url[scheme_len..];
    let rest_bytes = rest.as_bytes();
    let mut end = rest_bytes.len();
    let mut colon = None;
    let mut needs_fallback = false;
    let mut has_upper = false;
    for (i, &b) in rest_bytes.iter().enumerate() {
        match b {
            b'/' | b'?' | b'#' => {
                end = i;
                break;
            }
            b':' => {
                if colon.is_none() {
                    colon = Some(i);
                } else {
                    needs_fallback = true;
                    break;
                }
            }
            b'@' | b'[' | b']' | b'%' | b'\\' | 0..=0x20 | 0x7f..=u8::MAX => {
                needs_fallback = true;
                break;
            }
            b'A'..=b'Z' if colon.is_none() => {
                has_upper = true;
            }
            _ => {}
        }
    }

    if !needs_fallback {
        let host = &rest[..colon.unwrap_or(end)];
        if !host.is_empty() {
            return if has_upper {
                Cow::Owned(host.to_ascii_lowercase())
            } else {
                Cow::Borrowed(host)
            };
        }
    }

    url::Url::parse(raw_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .map(Cow::Owned)
        .unwrap_or(Cow::Borrowed(""))
}

/// Applies a frosted translucent modal surface, continuous corners, specular rim,
/// multi-layer drop shadows, and a centered scale transition.
pub fn apply_modal_surface(dialog: El, palette: &ThemePalette) -> El {
    let blur = BackdropBlur::new(24.0).saturate(palette.backdrop_saturate);
    let mut styled = dialog
        .continuous_corners()
        .radius(14.0)
        .clip_rounded(14.0)
        .backdrop_blur(blur)
        .fill(palette.surface_glass)
        .border(1.0, palette.border_elevated)
        .transition(Transition::scale(0.97));
    for shadow in palette.modal_shadows() {
        styled = styled.box_shadow(shadow);
    }
    styled
}

/// Applies a compact floating surface (e.g. find bar, download toast, pagination pill)
/// with continuous corners, backdrop blur, elevated border, and multi-layer shadow.
pub fn apply_floating_surface(panel: El, palette: &ThemePalette, radius: f32) -> El {
    let blur = BackdropBlur::new(20.0).saturate(palette.backdrop_saturate);
    let mut styled = panel
        .continuous_corners()
        .radius(radius)
        .clip_rounded(radius)
        .backdrop_blur(blur)
        .fill(palette.surface_glass)
        .border(1.0, palette.border_elevated);
    for shadow in palette.floating_shadows() {
        styled = styled.box_shadow(shadow);
    }
    styled
}

/// Returns the user-facing mode label matching the active theme preset's tone.
pub fn mode_label(mode: InputMode, palette: &ThemePalette) -> &'static str {
    if palette.friendly_labels {
        mode.friendly_label()
    } else {
        mode.label()
    }
}

/// Borderless 24x24 icon close button with subtle hover/press wash and press scale feedback.
pub fn close_button(
    key_name: &str,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let icon_style = palette.text_style(14.0, 500.0, Family::Sans);
    el().key(key_name)
        .role("button")
        .size(24.0, 24.0)
        .radius(7.0)
        .continuous_corners()
        .center()
        .shrink_by(0.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(palette.surface_hover)
        .press_fill(palette.surface_press)
        .press_scale(0.93)
        .on_press(on_press)
        .child(text("×").font(icon_style).color(palette.fg_muted))
}

/// Whisper-quiet 1pt horizontal hairline divider.
pub fn hairline_h(palette: &ThemePalette) -> El {
    el().w_full()
        .h(1.0)
        .shrink_by(0.0)
        .fill(palette.border_subtle)
}

/// Whisper-quiet 1pt vertical hairline divider of the given height in points.
pub fn hairline_v(palette: &ThemePalette, height: f32) -> El {
    el().w(1.0)
        .h(height)
        .shrink_by(0.0)
        .fill(palette.border_subtle)
}

/// Circular indicator dot sized in points.
pub fn status_dot(color: Color, size: f32) -> El {
    el().size(size, size)
        .radius(size * 0.5)
        .shrink_by(0.0)
        .fill(color)
}

/// Recessed monospace keycap pill for keyboard shortcuts.
pub fn kbd_pill(label: &str, palette: &ThemePalette) -> El {
    let kbd_style = palette.text_style(10.5, 550.0, Family::Mono);
    el().px(6.0)
        .py(2.0)
        .radius(5.0)
        .continuous_corners()
        .shrink_by(0.0)
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .child(
            text(label.to_string())
                .font(kbd_style)
                .color(palette.fg_muted),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_host_fast_path_matches_url_parse() {
        let cases = [
            "https://example.com/path?a=1#frag",
            "HTTPS://Docs.Example.ORG:8443/reference",
            "http://localhost:3000/dashboard",
            "http://127.0.0.1:8080/health",
            "http://[::1]:5173/",
            "https://user:pass@example.com/secret",
            "about:blank",
            "devtools://inspector",
            "not a url",
            "",
        ];
        for raw in cases {
            let expected = url::Url::parse(raw)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default();
            assert_eq!(url_host(raw).as_ref(), expected, "mismatch for {raw:?}");
        }
    }
}
