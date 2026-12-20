//! Extensible Settings modal overlay (`Cmd+,`, `:settings`, or top-rail `Settings` pill).

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use rune::{
    Color, El, Family, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input,
};
use slat_core::{AccentColor, CornerRadius, SlatGap, ThemeMode, UiFont, UiFontSize, WindowPadding};
use slat_deadbolt::VaultStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Appearance,
    Privacy,
    Deadbolt,
}

impl SettingsTab {
    pub const ALL: [Self; 4] = [
        Self::General,
        Self::Appearance,
        Self::Privacy,
        Self::Deadbolt,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Privacy => "Privacy",
            Self::Deadbolt => "Deadbolt",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SettingsPanelState {
    pub open: bool,
    pub tab: SettingsTab,
    pub search_engine_input: TextEdit,
    pub new_slat_url_input: TextEdit,
    pub widevine_path_input: TextEdit,
    pub feedback: Option<String>,
}

const SEARCH_PRESETS: [(&str, &str); 4] = [
    ("DuckDuckGo", "https://duckduckgo.com/?q={query}"),
    ("Kagi", "https://kagi.com/search?q={query}"),
    ("Google", "https://www.google.com/search?q={query}"),
    ("Brave", "https://search.brave.com/search?q={query}"),
];

const NEW_SLAT_PRESETS: [(&str, &str); 2] = [
    ("DuckDuckGo", "https://duckduckgo.com"),
    ("Blank", "about:blank"),
];

fn section_heading(title: &str, palette: &ThemePalette) -> El {
    let heading_style = palette.text_style(11.5, 600.0, Family::Sans);
    el().w_full().min_w(0.0).clip_x().child(
        text(title)
            .font(heading_style)
            .color(palette.accent)
            .truncate(),
    )
}

fn setting_card(title: &str, palette: &ThemePalette) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .padding(10.0)
        .gap(8.0)
        .radius(8.0)
        .fill(palette.well)
        .border(1.0, palette.border)
        .child(section_heading(title, palette))
}

fn choice_chip(
    key_name: &str,
    label: &str,
    active: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let badge_style = palette.text_style(11.0, 550.0, Family::Mono);
    el().key(key_name)
        .role("button")
        .px(8.0)
        .py(4.0)
        .radius(5.0)
        .shrink_by(0.0)
        .fill(if active {
            palette.surface_active
        } else {
            palette.surface
        })
        .border(
            1.0,
            if active {
                palette.accent
            } else {
                palette.border
            },
        )
        .on_press(on_press)
        .child(text(label).font(badge_style).color(if active {
            palette.fg
        } else {
            palette.fg_muted
        }))
}

fn swatch_chip(
    key_name: &str,
    label: &str,
    swatch: Color,
    active: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let badge_style = palette.text_style(11.0, 550.0, Family::Mono);
    row()
        .key(key_name)
        .role("button")
        .px(8.0)
        .py(4.0)
        .gap(6.0)
        .radius(5.0)
        .center_y()
        .shrink_by(0.0)
        .fill(if active {
            palette.surface_active
        } else {
            palette.surface
        })
        .border(
            1.0,
            if active {
                palette.accent
            } else {
                palette.border
            },
        )
        .on_press(on_press)
        .child(
            el().size(10.0, 10.0)
                .radius(5.0)
                .shrink_by(0.0)
                .fill(swatch),
        )
        .child(text(label).font(badge_style).color(if active {
            palette.fg
        } else {
            palette.fg_muted
        }))
}

fn action_button(
    key_name: &str,
    label: &str,
    primary: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let btn_style = palette.text_style(11.0, 600.0, Family::Mono);
    el().key(key_name)
        .role("button")
        .px(9.0)
        .py(5.0)
        .radius(5.0)
        .shrink_by(0.0)
        .fill(if primary {
            palette.accent
        } else {
            palette.surface
        })
        .border(
            1.0,
            if primary {
                palette.accent
            } else {
                palette.border
            },
        )
        .on_press(on_press)
        .child(text(label).font(btn_style).color(if primary {
            palette.accent_fg
        } else {
            palette.fg_muted
        }))
}

fn single_line_field(
    key_name: &str,
    label: &str,
    placeholder: &str,
    value: &TextEdit,
    palette: &ThemePalette,
    accessor: fn(&mut SlatApp) -> &mut TextEdit,
    on_submit: fn(&mut SlatApp),
) -> El {
    let input_style = palette.text_style(11.5, 450.0, Family::Mono);
    text_input(value, input_style)
        .key(key_name)
        .label(label)
        .grow(1.0)
        .min_w(0.0)
        .px(8.0)
        .py(5.0)
        .radius(5.0)
        .fill(palette.surface)
        .border(1.0, palette.border)
        .color(palette.fg)
        .placeholder(placeholder, palette.fg_subtle)
        .caret(palette.accent, palette.accent_soft)
        .single_line()
        .on_edit(accessor)
        .on_submit(move |app: &mut SlatApp, _tx: &mut Tx| {
            on_submit(app);
        })
        .on_input_key(|app: &mut SlatApp, ev: &KeyEvent, _tx| match ev.key {
            Key::Escape => {
                app.close_settings();
                true
            }
            _ => false,
        })
}

fn render_general_tab(state: &SlatApp, palette: &ThemePalette) -> El {
    let body_style = palette.text_style(11.5, 450.0, Family::Sans);

    let mut search_presets_top = row().w_full().min_w(0.0).gap(6.0).center_y();
    let mut search_presets_bot = row().w_full().min_w(0.0).gap(6.0).center_y();
    for (idx, (label, tmpl)) in SEARCH_PRESETS.iter().enumerate() {
        let chip = choice_chip(
            match idx {
                0 => "settings-search-ddg",
                1 => "settings-search-kagi",
                2 => "settings-search-google",
                _ => "settings-search-brave",
            },
            label,
            state.config.search_engine_url == *tmpl,
            palette,
            move |app, _tx| app.set_search_engine_url(tmpl),
        );
        if idx < 2 {
            search_presets_top = search_presets_top.child(chip);
        } else {
            search_presets_bot = search_presets_bot.child(chip);
        }
    }

    let search_input_row = row()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .child(single_line_field(
            "settings-search-input",
            "Search URL template",
            "https://duckduckgo.com/?q={query}",
            &state.settings.search_engine_input,
            palette,
            |app| &mut app.settings.search_engine_input,
            SlatApp::save_search_engine_from_settings,
        ))
        .child(action_button(
            "settings-search-save",
            "Save",
            true,
            palette,
            |app, _tx| app.save_search_engine_from_settings(),
        ));

    let search_card = setting_card("Search Engine", palette)
        .child(
            text("Use {query} where search terms should be inserted.")
                .font(body_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(search_presets_top)
        .child(search_presets_bot)
        .child(search_input_row);

    let mut new_slat_presets = row().w_full().min_w(0.0).gap(6.0).center_y();
    for (idx, (label, url)) in NEW_SLAT_PRESETS.iter().enumerate() {
        let chip = choice_chip(
            if idx == 0 {
                "settings-newslat-ddg"
            } else {
                "settings-newslat-blank"
            },
            label,
            state.config.default_new_slat_url == *url,
            palette,
            move |app, _tx| app.set_default_new_slat_url(url),
        );
        new_slat_presets = new_slat_presets.child(chip);
    }

    let new_slat_input_row = row()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .child(single_line_field(
            "settings-newslat-input",
            "Default new Slat URL",
            "https://duckduckgo.com",
            &state.settings.new_slat_url_input,
            palette,
            |app| &mut app.settings.new_slat_url_input,
            SlatApp::save_new_slat_url_from_settings,
        ))
        .child(action_button(
            "settings-newslat-save",
            "Save",
            true,
            palette,
            |app, _tx| app.save_new_slat_url_from_settings(),
        ));

    let new_slat_card = setting_card("New Slat Page", palette)
        .child(
            text("Initial URL loaded when opening a new Slat (Cmd+T).")
                .font(body_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(new_slat_presets)
        .child(new_slat_input_row);

    col()
        .key("settings-pane-general")
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(search_card)
        .child(new_slat_card)
}

fn font_key(font: UiFont) -> &'static str {
    match font {
        UiFont::OpenMono => "settings-font-openmono",
        UiFont::Katagami => "settings-font-katagami",
        UiFont::Geist => "settings-font-geist",
        UiFont::GeistMono => "settings-font-geist-mono",
        UiFont::PaperMono => "settings-font-paper-mono",
    }
}

fn font_size_key(size: UiFontSize) -> &'static str {
    match size {
        UiFontSize::Small => "settings-fontsize-small",
        UiFontSize::Regular => "settings-fontsize-regular",
        UiFontSize::Large => "settings-fontsize-large",
    }
}

fn accent_key(accent: AccentColor) -> &'static str {
    match accent {
        AccentColor::Blue => "settings-accent-blue",
        AccentColor::Indigo => "settings-accent-indigo",
        AccentColor::Emerald => "settings-accent-emerald",
        AccentColor::Amber => "settings-accent-amber",
        AccentColor::Rose => "settings-accent-rose",
        AccentColor::Graphite => "settings-accent-graphite",
    }
}

fn padding_key(padding: WindowPadding) -> &'static str {
    match padding {
        WindowPadding::None => "settings-padding-none",
        WindowPadding::Subtle => "settings-padding-subtle",
        WindowPadding::Cozy => "settings-padding-cozy",
    }
}

fn gap_key(gap: SlatGap) -> &'static str {
    match gap {
        SlatGap::Tight => "settings-gap-tight",
        SlatGap::Default => "settings-gap-default",
        SlatGap::Wide => "settings-gap-wide",
    }
}

fn radius_key(radius: CornerRadius) -> &'static str {
    match radius {
        CornerRadius::Sharp => "settings-radius-sharp",
        CornerRadius::Rounded => "settings-radius-rounded",
        CornerRadius::Soft => "settings-radius-soft",
    }
}

fn render_appearance_tab(state: &SlatApp, palette: &ThemePalette) -> El {
    let body_style = palette.text_style(11.5, 450.0, Family::Sans);
    let sub_style = palette.text_style(11.0, 500.0, Family::Mono);

    let theme_row = row()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .child(choice_chip(
            "settings-theme-system",
            "System",
            state.config.theme == ThemeMode::System,
            palette,
            |app, _tx| app.set_theme_mode(ThemeMode::System),
        ))
        .child(choice_chip(
            "settings-theme-light",
            "Light",
            state.config.theme == ThemeMode::Light,
            palette,
            |app, _tx| app.set_theme_mode(ThemeMode::Light),
        ))
        .child(choice_chip(
            "settings-theme-dark",
            "Dark",
            state.config.theme == ThemeMode::Dark,
            palette,
            |app, _tx| app.set_theme_mode(ThemeMode::Dark),
        ));

    let theme_card = setting_card("Theme", palette)
        .child(
            text("Choose Slat's interface appearance across Spaces and overlays.")
                .font(body_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(theme_row);

    let mut accent_top = row().w_full().min_w(0.0).gap(6.0).center_y();
    let mut accent_bot = row().w_full().min_w(0.0).gap(6.0).center_y();
    for (idx, accent) in AccentColor::ALL.into_iter().enumerate() {
        let chip = swatch_chip(
            accent_key(accent),
            accent.label(),
            ThemePalette::accent_swatch(accent, palette.is_dark),
            state.config.accent_color == accent,
            palette,
            move |app, _tx| app.set_accent_color(accent),
        );
        if idx < 3 {
            accent_top = accent_top.child(chip);
        } else {
            accent_bot = accent_bot.child(chip);
        }
    }

    let accent_card = setting_card("Accent Color", palette)
        .child(
            text("Highlight color for focused Slats, active pills, and primary actions.")
                .font(body_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(accent_top)
        .child(accent_bot);

    let mut fonts_top = row().w_full().min_w(0.0).gap(6.0).center_y();
    let mut fonts_bot = row().w_full().min_w(0.0).gap(6.0).center_y();
    for (idx, font) in UiFont::ALL.into_iter().enumerate() {
        let chip = choice_chip(
            font_key(font),
            font.label(),
            state.config.ui_font == font,
            palette,
            move |app, tx| app.set_ui_font(font, Some(tx)),
        );
        if idx < 3 {
            fonts_top = fonts_top.child(chip);
        } else {
            fonts_bot = fonts_bot.child(chip);
        }
    }

    let mut size_row = row().w_full().min_w(0.0).gap(6.0).center_y();
    for size in UiFontSize::ALL {
        size_row = size_row.child(choice_chip(
            font_size_key(size),
            size.label(),
            state.config.font_size == size,
            palette,
            move |app, _tx| app.set_font_size(size),
        ));
    }

    let typography_card = setting_card("Typography", palette)
        .child(
            text("UI typeface")
                .font(sub_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(fonts_top)
        .child(fonts_bot)
        .child(
            text("Text size")
                .font(sub_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(size_row);

    let mut padding_row = row().w_full().min_w(0.0).gap(6.0).center_y();
    for pad in WindowPadding::ALL {
        padding_row = padding_row.child(choice_chip(
            padding_key(pad),
            pad.label(),
            state.config.window_padding == pad,
            palette,
            move |app, _tx| app.set_window_padding(pad),
        ));
    }

    let mut gap_row = row().w_full().min_w(0.0).gap(6.0).center_y();
    for gap in SlatGap::ALL {
        gap_row = gap_row.child(choice_chip(
            gap_key(gap),
            gap.label(),
            state.config.slat_gap == gap,
            palette,
            move |app, _tx| app.set_slat_gap(gap),
        ));
    }

    let mut radius_row = row().w_full().min_w(0.0).gap(6.0).center_y();
    for radius in CornerRadius::ALL {
        radius_row = radius_row.child(choice_chip(
            radius_key(radius),
            radius.label(),
            state.config.corner_radius == radius,
            palette,
            move |app, _tx| app.set_corner_radius(radius),
        ));
    }

    let spacing_card = setting_card("Workspace Layout & Corners", palette)
        .child(
            text("Window padding (breathing room around Slats)")
                .font(sub_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(padding_row)
        .child(
            text("Gap between Slats")
                .font(sub_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(gap_row)
        .child(
            text("Slat corner radius")
                .font(sub_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(radius_row);

    col()
        .key("settings-pane-appearance")
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(theme_card)
        .child(accent_card)
        .child(typography_card)
        .child(spacing_card)
}

fn render_privacy_tab(state: &SlatApp, palette: &ThemePalette) -> El {
    let body_style = palette.text_style(11.5, 450.0, Family::Sans);
    let mono_style = palette.text_style(11.0, 500.0, Family::Mono);

    let auto_update_label = if state.config.auto_update_filters {
        "Auto-update filters: On"
    } else {
        "Auto-update filters: Off"
    };

    let filters_actions = row()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .child(choice_chip(
            "settings-auto-filters-toggle",
            auto_update_label,
            state.config.auto_update_filters,
            palette,
            |app, _tx| app.toggle_auto_update_filters(),
        ))
        .child(action_button(
            "settings-reload-filters",
            "Reload",
            false,
            palette,
            |app, _tx| app.reload_filters_from_settings(),
        ));

    let filters_card = setting_card("Filter Lists & Shield", palette)
        .child(
            text("Manage request-layer EasyList / EasyPrivacy rules and tracking parameter stripping.")
                .font(body_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(filters_actions);

    let (site_host, shield_on) = state
        .workspace
        .active_space()
        .focused()
        .and_then(|s| url::Url::parse(&s.url).ok())
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .map(|host| {
            let enabled = state
                .store
                .get_site_pref(&host)
                .map(|p| p.shield_enabled)
                .unwrap_or(true);
            (Some(host), enabled)
        })
        .unwrap_or((None, true));

    let site_status_text = match &site_host {
        Some(host) => format!(
            "Site {host}: Shield {}",
            if shield_on { "ON" } else { "OFF" }
        ),
        None => "No active web site focused.".to_string(),
    };

    let mut site_card = setting_card("Focused Site Shield", palette)
        .key("settings-card-site-shield")
        .child(
            el().key("settings-site-shield-status")
                .w_full()
                .min_w(0.0)
                .clip_x()
                .child(
                    text(site_status_text)
                        .font(mono_style)
                        .color(if site_host.is_some() {
                            if shield_on {
                                palette.success
                            } else {
                                palette.warning
                            }
                        } else {
                            palette.fg_subtle
                        })
                        .truncate(),
                ),
        );
    if site_host.is_some() {
        site_card = site_card.child(
            row()
                .key("settings-site-shield-actions")
                .w_full()
                .min_w(0.0)
                .child(action_button(
                    "settings-toggle-site-shield",
                    if shield_on {
                        "Disable Shield"
                    } else {
                        "Enable Shield"
                    },
                    false,
                    palette,
                    |app, _tx| app.toggle_shield_for_focused(),
                )),
        );
    }

    let widevine_row = row()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .child(single_line_field(
            "settings-widevine-input",
            "Widevine CDM directory path",
            "/path/to/WidevineCdm (optional)",
            &state.settings.widevine_path_input,
            palette,
            |app| &mut app.settings.widevine_path_input,
            SlatApp::save_widevine_path_from_settings,
        ))
        .child(action_button(
            "settings-widevine-save",
            "Save",
            true,
            palette,
            |app, _tx| app.save_widevine_path_from_settings(),
        ))
        .child(action_button(
            "settings-widevine-clear",
            "Clear",
            false,
            palette,
            |app, _tx| app.clear_widevine_path_from_settings(),
        ));

    let widevine_card = setting_card("Widevine CDM (Optional)", palette)
        .child(
            text(
                "Path to a local Widevine CDM bundle for DRM media. Restart Slat Engine to apply.",
            )
            .font(body_style)
            .color(palette.fg_muted)
            .w_full()
            .wrap(),
        )
        .child(widevine_row);

    col()
        .key("settings-pane-privacy")
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(filters_card)
        .child(site_card)
        .child(widevine_card)
}

fn render_deadbolt_tab(state: &SlatApp, palette: &ThemePalette) -> El {
    let body_style = palette.text_style(11.5, 450.0, Family::Sans);
    let mono_style = palette.text_style(11.0, 500.0, Family::Mono);

    let (status_label, status_color) = match &state.vault_status {
        VaultStatus::Ready => ("Vault status: Ready", palette.success),
        VaultStatus::Locked { touch_id_ready } => {
            if *touch_id_ready {
                ("Vault status: Locked (Touch ID ready)", palette.warning)
            } else {
                ("Vault status: Locked", palette.warning)
            }
        }
        VaultStatus::NotRunning => ("Vault status: Daemon not running", palette.fg_subtle),
        VaultStatus::ProtocolMismatch { expected, found } => {
            let _ = (expected, found);
            ("Vault status: Protocol mismatch", palette.danger)
        }
    };

    let mut vault_card = setting_card("Deadbolt Daemon", palette)
        .key("settings-card-deadbolt-daemon")
        .child(
            el().key("settings-deadbolt-status")
                .w_full()
                .min_w(0.0)
                .clip_x()
                .child(
                    text(status_label)
                        .font(mono_style)
                        .color(status_color)
                        .truncate(),
                ),
        );

    match &state.vault_status {
        VaultStatus::Locked { .. } => {
            vault_card = vault_card.child(
                row()
                    .key("settings-deadbolt-actions")
                    .w_full()
                    .min_w(0.0)
                    .child(action_button(
                        "settings-deadbolt-unlock",
                        "Unlock Vault",
                        true,
                        palette,
                        |app, _tx| app.trigger_deadbolt_unlock(),
                    )),
            );
        }
        VaultStatus::Ready => {
            vault_card = vault_card.child(
                row()
                    .key("settings-deadbolt-actions")
                    .w_full()
                    .min_w(0.0)
                    .child(action_button(
                        "settings-deadbolt-picker",
                        "Open Autofill Picker",
                        false,
                        palette,
                        |app, _tx| {
                            app.close_settings();
                            app.open_deadbolt_picker();
                        },
                    )),
            );
        }
        _ => {}
    }

    let passkeys_card = setting_card("Autofill & WebAuthn Passkeys", palette).child(
        text(
            "Slat connects directly to your local Deadbolt daemon over daemon.sock for \
             Cmd+Shift+P autofill, login capture prompts, and WebAuthn passkeys. \
             Run `deadbolt touchid on` in Terminal to enable Touch ID prompts.",
        )
        .font(body_style)
        .color(palette.fg_muted)
        .w_full()
        .wrap(),
    );

    col()
        .key("settings-pane-deadbolt")
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(vault_card)
        .child(passkeys_card)
}

pub fn view(state: &SlatApp, palette: &ThemePalette, win_w: f32, win_h: f32) -> El {
    let title_style = palette.text_style(14.0, 600.0, Family::Sans);
    let mono_style = palette.text_style(11.0, 450.0, Family::Mono);
    let nav_style = palette.text_style(12.0, 550.0, Family::Sans);

    let dialog_w = (win_w - 48.0).clamp(320.0, 680.0);
    let dialog_max_h = (win_h - 96.0).clamp(260.0, 560.0);
    let scroll_max_h = (dialog_max_h - 112.0).max(120.0);

    let header = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(
            el().grow(1.0).min_w(0.0).clip_x().child(
                text("Settings")
                    .font(title_style)
                    .color(palette.fg)
                    .truncate(),
            ),
        )
        .child(
            text("Cmd+, / Esc")
                .font(mono_style)
                .color(palette.fg_subtle),
        )
        .child(
            el().key("settings-close-btn")
                .role("button")
                .px(7.0)
                .py(2.0)
                .radius(5.0)
                .shrink_by(0.0)
                .fill(palette.well)
                .border(1.0, palette.border)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.close_settings();
                })
                .child(text("×").font(mono_style).color(palette.fg_muted)),
        );

    let tab_content = match state.settings.tab {
        SettingsTab::General => render_general_tab(state, palette),
        SettingsTab::Appearance => render_appearance_tab(state, palette),
        SettingsTab::Privacy => render_privacy_tab(state, palette),
        SettingsTab::Deadbolt => render_deadbolt_tab(state, palette),
    };

    let content_scroll = col()
        .key("settings-content-scroll")
        .grow(1.0)
        .min_w(0.0)
        .max_h(scroll_max_h)
        .gap(10.0)
        .scroll(ScrollSpec::default())
        .child(tab_content);

    let body = if dialog_w >= 560.0 {
        let mut sidebar = col().w(136.0).shrink_by(0.0).gap(4.0);
        for tab in SettingsTab::ALL {
            let active = state.settings.tab == tab;
            sidebar = sidebar.child(
                el().key(format!("settings-tab-{}", tab.label().to_ascii_lowercase()))
                    .role("tab")
                    .w_full()
                    .px(10.0)
                    .py(7.0)
                    .radius(6.0)
                    .fill(if active {
                        palette.surface_active
                    } else {
                        Color::TRANSPARENT
                    })
                    .border(
                        1.0,
                        if active {
                            palette.accent
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                        app.set_settings_tab(tab);
                    })
                    .child(text(tab.label()).font(nav_style).color(if active {
                        palette.fg
                    } else {
                        palette.fg_muted
                    })),
            );
        }

        row()
            .w_full()
            .min_w(0.0)
            .gap(14.0)
            .items_start()
            .child(sidebar)
            .child(content_scroll)
    } else {
        let mut tabs_row = row().w_full().min_w(0.0).gap(6.0).center_y();
        for tab in SettingsTab::ALL {
            let active = state.settings.tab == tab;
            tabs_row = tabs_row.child(choice_chip(
                &format!("settings-tab-{}", tab.label().to_ascii_lowercase()),
                tab.label(),
                active,
                palette,
                move |app, _tx| app.set_settings_tab(tab),
            ));
        }

        col()
            .w_full()
            .min_w(0.0)
            .gap(10.0)
            .child(tabs_row)
            .child(content_scroll)
    };

    let footer_text = state
        .settings
        .feedback
        .as_deref()
        .unwrap_or("Config: ~/.config/slat/config.toml");

    let footer = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(
            el().grow(1.0).min_w(0.0).clip_x().child(
                text(footer_text)
                    .font(mono_style)
                    .color(if state.settings.feedback.is_some() {
                        palette.accent
                    } else {
                        palette.fg_subtle
                    })
                    .truncate(),
            ),
        )
        .child(action_button(
            "settings-reset-defaults",
            "Reset Defaults",
            false,
            palette,
            |app, tx| app.reset_settings_to_defaults(Some(tx)),
        ));

    let dialog = col()
        .key("settings-dialog")
        .role("dialog")
        .w(dialog_w)
        .max_w(dialog_w)
        .max_h(dialog_max_h)
        .padding(14.0)
        .gap(10.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(palette.surface)
        .border(1.0, palette.border_focus)
        .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
            app.close_settings();
        })
        .child(header)
        .child(body)
        .child(footer);

    col()
        .key("settings-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.35,
        })
        .child(dialog)
}
