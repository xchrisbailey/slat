//! Shared macOS-native glass surfaces, hairlines, close buttons, status dots, and keycaps.

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use rune::{BackdropBlur, Color, El, Family, Icon, Transition, Tx, el, icon, text};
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

static SETTINGS_GEAR_ICON: Icon = Icon {
    name: "slat-settings-gear",
    view: 24.0,
    body: concat!(
        r#"<path d="M9.25 5.80Q10.25 5.22 10.40 4.08L10.49 3.43Q10.64 2.30 11.78 2.30"#,
        r#"L12.22 2.30Q13.36 2.30 13.51 3.43L13.60 4.08Q13.75 5.22 14.75 5.80"#,
        r#"L16.00 6.52Q16.99 7.09 18.06 6.65L18.66 6.40Q19.72 5.97 20.30 6.96"#,
        r#"L20.51 7.34Q21.09 8.33 20.18 9.03L19.66 9.43Q18.75 10.13 18.75 11.28"#,
        r#"L18.75 12.72Q18.75 13.87 19.66 14.57L20.18 14.97Q21.09 15.67 20.51 16.66"#,
        r#"L20.30 17.04Q19.72 18.03 18.66 17.60L18.06 17.35Q16.99 16.91 16.00 17.48"#,
        r#"L14.75 18.20Q13.75 18.78 13.60 19.92L13.51 20.57Q13.36 21.70 12.22 21.70"#,
        r#"L11.78 21.70Q10.64 21.70 10.49 20.57L10.40 19.92Q10.25 18.78 9.25 18.20"#,
        r#"L8.00 17.48Q7.01 16.91 5.94 17.35L5.34 17.60Q4.28 18.03 3.70 17.04"#,
        r#"L3.49 16.66Q2.91 15.67 3.82 14.97L4.34 14.57Q5.25 13.87 5.25 12.72"#,
        r#"L5.25 11.28Q5.25 10.13 4.34 9.43L3.82 9.03Q2.91 8.33 3.49 7.34"#,
        r#"L3.70 6.96Q4.28 5.97 5.34 6.40L5.94 6.65Q7.01 7.09 8.00 6.52L9.25 5.80Z""#,
        r#" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"/>"#,
        r#"<circle cx="12" cy="12" r="3" fill="none" stroke="currentColor" stroke-width="1.85"/>"#,
    ),
};

/// Monochrome 6-tooth settings gear SVG icon tinted to `color`.
pub fn settings_icon(color: Color, size: f32) -> El {
    icon(&SETTINGS_GEAR_ICON, size).color(color).shrink_by(0.0)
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
    fn settings_gear_icon_is_valid_svg() {
        assert_eq!(SETTINGS_GEAR_ICON.view_box(), Some([0.0, 0.0, 24.0, 24.0]));
        let svg = format!(
            r#"<svg viewBox="0 0 {} {}">{}</svg>"#,
            SETTINGS_GEAR_ICON.view, SETTINGS_GEAR_ICON.view, SETTINGS_GEAR_ICON.body
        );
        assert!(rune::admit_icon_svg(&svg).is_ok());
    }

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
