//! Extensible Settings modal overlay (`Cmd+,`, `:settings`, or top-rail settings icon button).

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use crate::updater::{CURRENT_VERSION, UpdateState};
use crate::views::chrome;
use rune::{
    Color, El, Family, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input,
};
use slat_core::{
    AccentColor, CornerRadius, KEYBINDING_SPECS, KeybindingCategory, KeymapOverrides, RailPosition,
    SlatGap, ThemeMode, ThemePreset, UiFont, UiFontSize, WindowPadding,
};
use slat_deadbolt::VaultStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Appearance,
    Keybindings,
    Privacy,
    Deadbolt,
}

impl SettingsTab {
    pub const ALL: [Self; 5] = [
        Self::General,
        Self::Appearance,
        Self::Keybindings,
        Self::Privacy,
        Self::Deadbolt,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Keybindings => "Keybindings",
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
    pub recording_action: Option<&'static str>,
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
    let heading_style = palette.text_style(12.5, 600.0, Family::Sans);
    el().w_full()
        .min_w(0.0)
        .clip_x()
        .child(text(title).font(heading_style).color(palette.fg).truncate())
}

fn setting_card(title: &str, palette: &ThemePalette) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .padding(13.0)
        .gap(9.0)
        .radius(10.0)
        .continuous_corners()
        .fill(palette.card_bg)
        .border(1.0, palette.border_subtle)
        .child(section_heading(title, palette))
}

fn segmented_track() -> El {
    row()
        .min_w(0.0)
        .padding(3.0)
        .gap(3.0)
        .radius(8.0)
        .continuous_corners()
        .center_y()
}

fn finish_segmented_track(track: El, palette: &ThemePalette) -> El {
    track.fill(palette.well).border(1.0, palette.border_subtle)
}

fn segment_chip(
    key_name: &str,
    label: &str,
    active: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let chip_style = palette.text_style(11.5, if active { 600.0 } else { 500.0 }, Family::Sans);
    let mut chip = el()
        .key(key_name)
        .role("button")
        .px(10.0)
        .py(4.5)
        .radius(6.0)
        .continuous_corners()
        .shrink_by(0.0)
        .press_scale(0.97)
        .on_press(on_press);
    if active {
        chip = chip
            .fill(palette.surface)
            .box_shadow(palette.segment_shadow())
            .border(1.0, palette.border_subtle);
    } else {
        chip = chip
            .fill(Color::TRANSPARENT)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press);
    }
    chip.child(text(label).font(chip_style).color(if active {
        palette.fg
    } else {
        palette.fg_muted
    }))
}

fn choice_chip(
    key_name: &str,
    label: &str,
    active: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let chip_style = palette.text_style(11.5, if active { 600.0 } else { 500.0 }, Family::Sans);
    let mut chip = el()
        .key(key_name)
        .role("button")
        .px(10.0)
        .py(5.0)
        .radius(7.0)
        .continuous_corners()
        .shrink_by(0.0)
        .press_scale(0.97)
        .on_press(on_press);
    if active {
        chip = chip
            .fill(palette.surface_active)
            .border(1.0, palette.border_focus);
    } else {
        chip = chip
            .fill(palette.surface)
            .border(1.0, palette.border_subtle)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press);
    }
    chip.child(text(label).font(chip_style).color(if active {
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
    let chip_style = palette.text_style(11.5, if active { 600.0 } else { 500.0 }, Family::Sans);
    let mut chip = row()
        .key(key_name)
        .role("button")
        .px(9.0)
        .py(5.0)
        .gap(6.0)
        .radius(7.0)
        .continuous_corners()
        .center_y()
        .shrink_by(0.0)
        .press_scale(0.97)
        .on_press(on_press);
    if active {
        chip = chip
            .fill(palette.surface_active)
            .border(1.0, palette.border_focus);
    } else {
        chip = chip
            .fill(palette.surface)
            .border(1.0, palette.border_subtle)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press);
    }
    chip.child(chrome::status_dot(swatch, 11.0)).child(
        text(label)
            .font(chip_style)
            .color(if active { palette.fg } else { palette.fg_muted }),
    )
}

fn action_button(
    key_name: &str,
    label: &str,
    primary: bool,
    palette: &ThemePalette,
    on_press: impl Fn(&mut SlatApp, &mut Tx) + 'static,
) -> El {
    let btn_style = palette.text_style(11.5, 600.0, Family::Sans);
    let mut btn = el()
        .key(key_name)
        .role("button")
        .px(11.0)
        .py(6.0)
        .radius(7.0)
        .continuous_corners()
        .shrink_by(0.0)
        .press_scale(0.96)
        .on_press(on_press);
    if primary {
        btn = btn
            .fill(palette.accent)
            .hover_brightness(1.06)
            .press_brightness(0.94);
    } else {
        btn = btn
            .fill(palette.surface)
            .border(1.0, palette.border)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press);
    }
    btn.child(text(label).font(btn_style).color(if primary {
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
        .px(10.0)
        .py(6.5)
        .radius(7.0)
        .continuous_corners()
        .fill(palette.well)
        .border(1.0, palette.border_subtle)
        .focus_ring(2.0, 0.0, palette.accent_soft)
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

    let mut new_slat_track = segmented_track();
    for (idx, (label, url)) in NEW_SLAT_PRESETS.iter().enumerate() {
        let chip = segment_chip(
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
        new_slat_track = new_slat_track.child(chip);
    }
    let new_slat_presets = row()
        .w_full()
        .min_w(0.0)
        .child(finish_segmented_track(new_slat_track, palette));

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

    let (update_status_text, update_status_color) = match &state.update_state {
        UpdateState::Idle => (
            "Checks GitHub Releases (signed & notarized DMGs).".to_string(),
            palette.fg_muted,
        ),
        UpdateState::Checking => ("Checking for updates…".to_string(), palette.fg_muted),
        UpdateState::UpToDate { .. } => ("Slat is up to date.".to_string(), palette.success),
        UpdateState::Available(r) => (
            format!("Update v{} is available.", r.version),
            palette.accent,
        ),
        UpdateState::Downloading {
            release,
            progress_pct: Some(pct),
        } => (
            format!("Downloading v{} ({pct}%)…", release.version),
            palette.fg_muted,
        ),
        UpdateState::Downloading {
            release,
            progress_pct: None,
        } => (
            format!("Downloading v{}…", release.version),
            palette.fg_muted,
        ),
        UpdateState::Verifying { .. } => (
            "Verifying checksum, signature & Gatekeeper…".to_string(),
            palette.fg_muted,
        ),
        UpdateState::Installing { .. } => (
            "Installing update & restarting…".to_string(),
            palette.accent,
        ),
        UpdateState::Error(err) => (err.clone(), palette.danger),
    };

    let auto_check_label = if state.config.auto_check_updates {
        "Auto-check updates: On"
    } else {
        "Auto-check updates: Off"
    };
    let auto_check_row = row().w_full().min_w(0.0).child(choice_chip(
        "settings-auto-check-updates",
        auto_check_label,
        state.config.auto_check_updates,
        palette,
        |app, _tx| app.toggle_auto_check_updates(),
    ));

    let mut update_actions = row().w_full().min_w(0.0).gap(6.0).center_y();
    if let UpdateState::Available(r) = &state.update_state {
        let install_label = format!("Install v{} & Relaunch", r.version);
        update_actions = update_actions
            .child(action_button(
                "settings-update-install",
                &install_label,
                true,
                palette,
                |app, _tx| app.install_available_update(),
            ))
            .child(action_button(
                "settings-update-notes",
                "Release Notes",
                false,
                palette,
                |app, _tx| app.open_update_release_notes(),
            ));
    }
    if !state.update_state.is_busy() {
        update_actions = update_actions.child(action_button(
            "settings-update-check",
            "Check for Updates",
            false,
            palette,
            |app, _tx| app.check_for_updates(true),
        ));
    }

    let updates_card = setting_card("Updates", palette)
        .child(
            text(format!("Current version: v{CURRENT_VERSION}"))
                .font(body_style)
                .color(palette.fg)
                .w_full()
                .wrap(),
        )
        .child(
            text(update_status_text)
                .font(body_style)
                .color(update_status_color)
                .w_full()
                .wrap(),
        )
        .child(auto_check_row)
        .child(update_actions);

    col()
        .key("settings-pane-general")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(search_card)
        .child(new_slat_card)
        .child(updates_card)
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

fn preset_key(preset: ThemePreset) -> &'static str {
    match preset {
        ThemePreset::Classic => "settings-preset-classic",
        ThemePreset::NeoTokyo => "settings-preset-neo-tokyo",
        ThemePreset::MacOsGlass => "settings-preset-macos-glass",
        ThemePreset::PaperStudio => "settings-preset-paper-studio",
        ThemePreset::SpatialAurora => "settings-preset-spatial-aurora",
    }
}

fn rail_key(pos: RailPosition) -> &'static str {
    match pos {
        RailPosition::Top => "settings-rail-top",
        RailPosition::Left => "settings-rail-left",
    }
}

fn preset_chip(preset: ThemePreset, active: bool, palette: &ThemePalette) -> El {
    let title_style = palette.text_style(11.5, if active { 600.0 } else { 520.0 }, Family::Sans);
    let sub_style = palette.text_style(10.0, 450.0, Family::Sans);
    let (bg_swatch, accent_swatch) = ThemePalette::preset_swatch(preset);

    let swatch_badge = row()
        .size(20.0, 20.0)
        .radius(6.0)
        .continuous_corners()
        .clip_rounded(6.0)
        .shrink_by(0.0)
        .border(1.0, palette.border)
        .child(el().w(10.0).h_full().fill(bg_swatch))
        .child(el().w(10.0).h_full().fill(accent_swatch));

    let mut chip = row()
        .key(preset_key(preset))
        .role("button")
        .grow(1.0)
        .min_w(0.0)
        .px(9.0)
        .py(7.0)
        .gap(8.0)
        .radius(9.0)
        .continuous_corners()
        .center_y()
        .clip_x()
        .press_scale(0.97)
        .on_press(move |app: &mut SlatApp, tx: &mut Tx| {
            app.set_theme_preset(preset, Some(tx));
        });

    if active {
        chip = chip
            .fill(palette.surface_active)
            .border(1.5, palette.border_focus)
            .box_shadow(palette.segment_shadow());
    } else {
        chip = chip
            .fill(palette.surface)
            .border(1.0, palette.border_subtle)
            .hover_fill(palette.surface_hover)
            .press_fill(palette.surface_press);
    }

    chip.child(swatch_badge).child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(1.0)
            .clip_x()
            .child(
                text(preset.label())
                    .font(title_style)
                    .color(if active { palette.fg } else { palette.fg_muted })
                    .truncate(),
            )
            .child(
                text(preset.subtitle())
                    .font(sub_style)
                    .color(palette.fg_subtle)
                    .truncate(),
            ),
    )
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
    let sub_style = palette.text_style(11.0, 500.0, Family::Sans);

    let mut presets_top = row().w_full().min_w(0.0).gap(6.0).center_y();
    let mut presets_bot = row().w_full().min_w(0.0).gap(6.0).center_y();
    for (idx, preset) in ThemePreset::ALL.into_iter().enumerate() {
        let chip = preset_chip(preset, state.config.theme_preset == preset, palette);
        if idx < 3 {
            presets_top = presets_top.child(chip);
        } else {
            presets_bot = presets_bot.child(chip);
        }
    }

    let theme_track = finish_segmented_track(
        segmented_track()
            .child(segment_chip(
                "settings-theme-system",
                "System",
                state.config.theme == ThemeMode::System,
                palette,
                |app, _tx| app.set_theme_mode(ThemeMode::System),
            ))
            .child(segment_chip(
                "settings-theme-light",
                "Light",
                state.config.theme == ThemeMode::Light,
                palette,
                |app, _tx| app.set_theme_mode(ThemeMode::Light),
            ))
            .child(segment_chip(
                "settings-theme-dark",
                "Dark",
                state.config.theme == ThemeMode::Dark,
                palette,
                |app, _tx| app.set_theme_mode(ThemeMode::Dark),
            )),
        palette,
    );

    let theme_card = setting_card("Theme Preset & Appearance", palette)
        .child(
            text("Switch between curated visual styles or fine-tune individual controls below.")
                .font(body_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(presets_top)
        .child(presets_bot)
        .child(
            text("Light / Dark override")
                .font(sub_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(row().w_full().min_w(0.0).child(theme_track));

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

    let mut size_track = segmented_track();
    for size in UiFontSize::ALL {
        size_track = size_track.child(segment_chip(
            font_size_key(size),
            size.label(),
            state.config.font_size == size,
            palette,
            move |app, _tx| app.set_font_size(size),
        ));
    }
    let size_row = row()
        .w_full()
        .min_w(0.0)
        .child(finish_segmented_track(size_track, palette));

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

    let mut padding_track = segmented_track();
    for pad in WindowPadding::ALL {
        padding_track = padding_track.child(segment_chip(
            padding_key(pad),
            pad.label(),
            state.config.window_padding == pad,
            palette,
            move |app, _tx| app.set_window_padding(pad),
        ));
    }
    let padding_row = row()
        .w_full()
        .min_w(0.0)
        .child(finish_segmented_track(padding_track, palette));

    let mut gap_track = segmented_track();
    for gap in SlatGap::ALL {
        gap_track = gap_track.child(segment_chip(
            gap_key(gap),
            gap.label(),
            state.config.slat_gap == gap,
            palette,
            move |app, _tx| app.set_slat_gap(gap),
        ));
    }
    let gap_row = row()
        .w_full()
        .min_w(0.0)
        .child(finish_segmented_track(gap_track, palette));

    let mut radius_track = segmented_track();
    for radius in CornerRadius::ALL {
        radius_track = radius_track.child(segment_chip(
            radius_key(radius),
            radius.label(),
            state.config.corner_radius == radius,
            palette,
            move |app, _tx| app.set_corner_radius(radius),
        ));
    }
    let radius_row = row()
        .w_full()
        .min_w(0.0)
        .child(finish_segmented_track(radius_track, palette));

    let mut rail_track = segmented_track();
    for pos in RailPosition::ALL {
        rail_track = rail_track.child(segment_chip(
            rail_key(pos),
            pos.label(),
            state.config.rail_position == pos,
            palette,
            move |app, _tx| app.set_rail_position(pos),
        ));
    }
    let mut rail_row = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(finish_segmented_track(rail_track, palette));
    if state.config.rail_position == RailPosition::Left {
        rail_row = rail_row.child(choice_chip(
            "settings-sidebar-toggle",
            if state.config.sidebar_collapsed {
                "Expand Sidebar"
            } else {
                "Collapse Sidebar"
            },
            state.config.sidebar_collapsed,
            palette,
            |app, _tx| app.toggle_sidebar_collapsed(),
        ));
    }

    let spacing_card = setting_card("Workspace Layout & Corners", palette)
        .child(
            text("Navigation rail placement")
                .font(sub_style)
                .color(palette.fg_muted)
                .w_full()
                .wrap(),
        )
        .child(rail_row)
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
        .gap(12.0)
        .child(theme_card)
        .child(accent_card)
        .child(typography_card)
        .child(spacing_card)
}

fn render_keybindings_tab(state: &SlatApp, palette: &ThemePalette) -> El {
    let body_style = palette.text_style(11.5, 450.0, Family::Sans);
    let label_style = palette.text_style(12.0, 500.0, Family::Sans);
    let keycap_style = palette.text_style(11.0, 600.0, Family::Mono);

    let intro_card = setting_card("Keyboard Shortcuts & Guardrails", palette)
        .key("settings-card-kb-intro")
        .child(
            text(
                "Click a shortcut button to record a new key or Cmd chord. Press Esc to cancel. \
                 Option / Option+Shift chords are reserved for Spaceman WM.",
            )
            .font(body_style)
            .color(palette.fg_muted)
            .w_full()
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .child(action_button(
                    "settings-kb-reset-all",
                    "Reset All Shortcuts",
                    false,
                    palette,
                    |app, _tx| app.reset_all_keybindings(),
                )),
        );

    let mut pane = col()
        .key("settings-pane-keybindings")
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(intro_card);

    let has_any_custom =
        !state.config.keybindings.bare.is_empty() || !state.config.keybindings.cmd.is_empty();
    let _ = has_any_custom;

    for category in KeybindingCategory::ALL {
        let cat_key = match category {
            KeybindingCategory::Navigation => "settings-kb-cat-nav",
            KeybindingCategory::SpacesAndSlats => "settings-kb-cat-spaces",
            KeybindingCategory::ModesAndPrivacy => "settings-kb-cat-modes",
        };
        let mut cat_card = setting_card(category.label(), palette).key(cat_key);

        for spec in KEYBINDING_SPECS.iter().filter(|s| s.category == category) {
            let is_recording = state.settings.recording_action == Some(spec.id);
            let effective = state.config.keybindings.effective_key_for(spec.id);
            let customized = state.config.keybindings.is_action_rebound(spec.id);
            let key_label = if is_recording {
                "Press key...".to_string()
            } else {
                KeymapOverrides::format_chord(&effective)
            };

            let action_id = spec.id;
            let mut record_btn = el()
                .key(format!("settings-kb-record-{}", spec.id))
                .role("button")
                .px(9.0)
                .py(4.0)
                .radius(6.0)
                .continuous_corners()
                .shrink_by(0.0)
                .press_scale(0.96)
                .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                    app.start_recording_keybinding(action_id);
                });

            if is_recording {
                record_btn = record_btn
                    .fill(palette.accent)
                    .border(1.0, palette.accent)
                    .child(text(key_label).font(keycap_style).color(palette.accent_fg));
            } else if customized {
                record_btn = record_btn
                    .fill(palette.surface_active)
                    .border(1.0, palette.border_focus)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press)
                    .child(text(key_label).font(keycap_style).color(palette.fg));
            } else {
                record_btn = record_btn
                    .fill(palette.surface)
                    .border(1.0, palette.border_subtle)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press)
                    .child(
                        text(key_label)
                            .font(keycap_style)
                            .color(if effective.is_empty() {
                                palette.fg_subtle
                            } else {
                                palette.fg_muted
                            }),
                    );
            }

            let mut row_el = row()
                .key(format!("settings-kb-row-{}", spec.id))
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .center_y()
                .child(
                    el().grow(1.0).min_w(0.0).clip_x().child(
                        text(spec.label)
                            .font(label_style)
                            .color(palette.fg)
                            .truncate(),
                    ),
                )
                .child(record_btn);

            if customized {
                row_el = row_el.child(
                    el().key(format!("settings-kb-reset-{}", spec.id))
                        .role("button")
                        .px(6.0)
                        .py(4.0)
                        .radius(6.0)
                        .continuous_corners()
                        .shrink_by(0.0)
                        .fill(Color::TRANSPARENT)
                        .hover_fill(palette.surface_hover)
                        .press_fill(palette.surface_press)
                        .press_scale(0.95)
                        .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                            app.reset_keybinding(action_id);
                        })
                        .child(text("Reset").font(body_style).color(palette.fg_subtle)),
                );
            }

            cat_card = cat_card.child(row_el);
        }

        pane = pane.child(cat_card);
    }

    pane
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
            row()
                .key("settings-site-shield-status")
                .w_full()
                .min_w(0.0)
                .gap(7.0)
                .center_y()
                .child(chrome::status_dot(
                    if site_host.is_some() {
                        if shield_on {
                            palette.success
                        } else {
                            palette.warning
                        }
                    } else {
                        palette.fg_subtle
                    },
                    6.5,
                ))
                .child(
                    el().grow(1.0).min_w(0.0).clip_x().child(
                        text(site_status_text)
                            .font(mono_style)
                            .color(if site_host.is_some() {
                                palette.fg
                            } else {
                                palette.fg_subtle
                            })
                            .truncate(),
                    ),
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
        .gap(12.0)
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
            row()
                .key("settings-deadbolt-status")
                .w_full()
                .min_w(0.0)
                .gap(7.0)
                .center_y()
                .child(chrome::status_dot(status_color, 6.5))
                .child(
                    el().grow(1.0).min_w(0.0).clip_x().child(
                        text(status_label)
                            .font(mono_style)
                            .color(palette.fg)
                            .truncate(),
                    ),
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
        .gap(12.0)
        .child(vault_card)
        .child(passkeys_card)
}

pub fn view(state: &SlatApp, palette: &ThemePalette, win_w: f32, win_h: f32) -> El {
    let title_style = palette.title_style(15.0);
    let mono_style = palette.text_style(11.0, 450.0, Family::Mono);

    let dialog_w = (win_w - 48.0).clamp(320.0, 700.0);
    let dialog_max_h = (win_h - 88.0).clamp(260.0, 580.0);
    let scroll_max_h = (dialog_max_h - 116.0).max(120.0);

    let header = row()
        .w_full()
        .min_w(0.0)
        .px(18.0)
        .py(13.0)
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
        .child(chrome::kbd_pill("Cmd+,", palette))
        .child(chrome::close_button(
            "settings-close-btn",
            palette,
            |app, _tx| {
                app.close_settings();
            },
        ));

    let tab_content = match state.settings.tab {
        SettingsTab::General => render_general_tab(state, palette),
        SettingsTab::Appearance => render_appearance_tab(state, palette),
        SettingsTab::Keybindings => render_keybindings_tab(state, palette),
        SettingsTab::Privacy => render_privacy_tab(state, palette),
        SettingsTab::Deadbolt => render_deadbolt_tab(state, palette),
    };

    let body = if dialog_w >= 560.0 {
        let mut sidebar = col().w(152.0).shrink_by(0.0).px(10.0).py(12.0).gap(3.0);
        for tab in SettingsTab::ALL {
            let active = state.settings.tab == tab;
            let nav_style =
                palette.text_style(12.5, if active { 600.0 } else { 500.0 }, Family::Sans);
            let mut item = row()
                .key(format!("settings-tab-{}", tab.label().to_ascii_lowercase()))
                .role("tab")
                .w_full()
                .px(10.0)
                .py(7.0)
                .gap(8.0)
                .radius(7.0)
                .continuous_corners()
                .center_y()
                .press_scale(0.98)
                .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                    app.set_settings_tab(tab);
                });
            if active {
                item = item
                    .fill(palette.surface_active)
                    .child(el().size(3.0, 14.0).radius(1.5).fill(palette.accent));
            } else {
                item = item
                    .fill(Color::TRANSPARENT)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press)
                    .child(el().size(3.0, 14.0));
            }
            item = item.child(text(tab.label()).font(nav_style).color(if active {
                palette.fg
            } else {
                palette.fg_muted
            }));
            sidebar = sidebar.child(item);
        }

        let content_scroll = col()
            .key("settings-content-scroll")
            .grow(1.0)
            .min_w(0.0)
            .max_h(scroll_max_h)
            .px(16.0)
            .py(14.0)
            .gap(12.0)
            .border_sides([0.0, 0.0, 0.0, 1.0], palette.border_subtle)
            .scroll(ScrollSpec::default())
            .child(tab_content);

        row()
            .w_full()
            .min_w(0.0)
            .items_start()
            .child(sidebar)
            .child(content_scroll)
    } else {
        let mut tabs_track = segmented_track();
        for tab in SettingsTab::ALL {
            let active = state.settings.tab == tab;
            tabs_track = tabs_track.child(segment_chip(
                &format!("settings-tab-{}", tab.label().to_ascii_lowercase()),
                tab.label(),
                active,
                palette,
                move |app, _tx| app.set_settings_tab(tab),
            ));
        }

        let content_scroll = col()
            .key("settings-content-scroll")
            .w_full()
            .min_w(0.0)
            .max_h(scroll_max_h)
            .gap(12.0)
            .scroll(ScrollSpec::default())
            .child(tab_content);

        col()
            .w_full()
            .min_w(0.0)
            .px(14.0)
            .py(12.0)
            .gap(10.0)
            .child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .scroll(ScrollSpec::default())
                    .child(finish_segmented_track(tabs_track, palette)),
            )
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
        .px(18.0)
        .py(10.0)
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

    let dialog = chrome::apply_modal_surface(
        col()
            .key("settings-dialog")
            .role("dialog")
            .w(dialog_w)
            .max_w(dialog_w)
            .max_h(dialog_max_h)
            .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
                app.close_settings();
            })
            .child(header)
            .child(chrome::hairline_h(palette))
            .child(body)
            .child(chrome::hairline_h(palette))
            .child(footer),
        palette,
    );

    col()
        .key("settings-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(palette.scrim)
        .child(dialog)
}
