//! Deadbolt autofill picker (`Cmd+Shift+P`) and non-blocking Save-Login banner.

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{Color, El, Family, ScrollSpec, Tx, col, el, row, text};
use slat_core::InputMode;
use slat_deadbolt::{LoginSummary, VaultStatus};

#[derive(Debug, Clone, Default)]
pub struct DeadboltPickerState {
    pub open: bool,
    pub slat_id: Option<slat_core::SlatId>,
    pub frame_id: String,
    pub origin: String,
    pub logins: Vec<LoginSummary>,
    pub selected: usize,
    pub loading: bool,
    pub error: Option<String>,
    pub generated_preview: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveLoginBanner {
    pub slat_id: slat_core::SlatId,
    pub origin: String,
    pub url: String,
    pub title: String,
    pub username: String,
    pub password: String,
    pub existing_login_ref: Option<String>,
}

pub fn render_picker(state: &SlatApp, palette: &ThemePalette) -> El {
    let title_style = palette.title_style(14.5);
    let body_style = palette.text_style(12.5, 500.0, Family::Sans);
    let btn_style = palette.text_style(11.5, 600.0, Family::Sans);
    let mono_style = palette.text_style(11.0, 500.0, Family::Mono);
    let pill_style = palette.text_style(10.0, 600.0, Family::Sans);

    let picker = &state.deadbolt_picker;
    let header = row()
        .key("deadbolt-picker-header")
        .w_full()
        .min_w(0.0)
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Deadbolt Autofill")
                        .font(title_style)
                        .color(palette.fg),
                )
                .child(
                    text(if picker.origin.is_empty() {
                        "No eligible origin".to_string()
                    } else {
                        picker.origin.clone()
                    })
                    .font(mono_style)
                    .color(palette.fg_subtle)
                    .truncate(),
                ),
        )
        .child(chrome::close_button(
            "deadbolt-picker-close",
            palette,
            |app, _tx| app.close_deadbolt_picker(),
        ));

    let mut content = col()
        .key("deadbolt-picker-content")
        .w_full()
        .min_w(0.0)
        .px(16.0)
        .py(12.0)
        .gap(10.0);

    match &state.vault_status {
        VaultStatus::Ready => {
            if let Some(ref err) = picker.error {
                content = content.child(
                    el().key("deadbolt-picker-err")
                        .w_full()
                        .padding(9.0)
                        .radius(8.0)
                        .continuous_corners()
                        .fill(palette.danger_soft)
                        .child(
                            text(err.clone())
                                .font(body_style)
                                .color(palette.danger)
                                .w_full()
                                .wrap(),
                        ),
                );
            }

            let conditional_passkeys = picker
                .slat_id
                .and_then(|sid| state.conditional_passkeys.get(&sid))
                .map(|c| c.passkeys.as_slice())
                .unwrap_or(&[]);
            let total_entries = conditional_passkeys.len() + picker.logins.len();

            if picker.loading {
                content = content.child(
                    el().key("deadbolt-picker-loading").child(
                        text("Loading logins...")
                            .font(body_style)
                            .color(palette.fg_muted),
                    ),
                );
            } else if total_entries == 0 {
                content = content.child(
                    el().key("deadbolt-picker-empty").child(
                        text("No saved logins for this origin")
                            .font(body_style)
                            .color(palette.fg_muted),
                    ),
                );
            } else {
                let mut list = col()
                    .key("deadbolt-login-list")
                    .role("listbox")
                    .w_full()
                    .max_h(220.0)
                    .gap(3.0)
                    .scroll(ScrollSpec::default());
                let sel = picker.selected.min(total_entries.saturating_sub(1));

                for (idx, pk) in conditional_passkeys.iter().enumerate() {
                    let is_sel = idx == sel;
                    let pk_ref = pk.passkey_ref.clone();
                    let title = pk
                        .username
                        .clone()
                        .filter(|u| !u.is_empty())
                        .unwrap_or_else(|| "Passkey".to_string());
                    let sub_label = match &pk.created {
                        Some(date) => format!("{} · {}", pk.vault, date),
                        None => pk.vault.clone(),
                    };
                    let mut item = row()
                        .key(format!("deadbolt-passkey-{idx}"))
                        .role("option")
                        .w_full()
                        .min_w(0.0)
                        .px(10.0)
                        .py(8.0)
                        .gap(8.0)
                        .radius(8.0)
                        .continuous_corners()
                        .center_y()
                        .clip_soft(0.0)
                        .press_scale(0.99);
                    if is_sel {
                        item = item.fill(palette.surface_active);
                    } else {
                        item = item
                            .fill(Color::TRANSPARENT)
                            .hover_fill(palette.surface_hover)
                            .press_fill(palette.surface_press);
                    }
                    list = list.child(
                        item.on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                            app.deadbolt_picker.selected = idx;
                            app.trigger_conditional_passkey_fill(&pk_ref);
                        })
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text(title).font(body_style).color(palette.fg).truncate())
                                .child(
                                    text(sub_label)
                                        .font(mono_style)
                                        .color(palette.fg_muted)
                                        .truncate(),
                                ),
                        )
                        .child(
                            el().px(7.0)
                                .py(2.0)
                                .radius(999.0)
                                .shrink_by(0.0)
                                .fill(palette.pill_bg)
                                .child(text("PASSKEY").font(pill_style).color(palette.pill_fg)),
                        ),
                    );
                }

                for (login_idx, login) in picker.logins.iter().enumerate() {
                    let row_idx = conditional_passkeys.len() + login_idx;
                    let is_sel = row_idx == sel;
                    let login_ref = login.login_ref.clone();
                    let sub_label = login
                        .username
                        .clone()
                        .unwrap_or_else(|| login.vault.clone());
                    let mut item = row()
                        .key(format!("deadbolt-login-{login_idx}"))
                        .role("option")
                        .w_full()
                        .min_w(0.0)
                        .px(10.0)
                        .py(8.0)
                        .gap(8.0)
                        .radius(8.0)
                        .continuous_corners()
                        .center_y()
                        .clip_soft(0.0)
                        .press_scale(0.99);
                    if is_sel {
                        item = item.fill(palette.surface_active);
                    } else {
                        item = item
                            .fill(Color::TRANSPARENT)
                            .hover_fill(palette.surface_hover)
                            .press_fill(palette.surface_press);
                    }
                    list = list.child(
                        item.on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                            app.deadbolt_picker.selected = row_idx;
                            app.trigger_deadbolt_fill(&login_ref, false);
                        })
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(
                                    text(login.title.clone())
                                        .font(body_style)
                                        .color(palette.fg)
                                        .truncate(),
                                )
                                .child(
                                    text(sub_label)
                                        .font(mono_style)
                                        .color(palette.fg_muted)
                                        .truncate(),
                                ),
                        )
                        .children(login.has_otp.then(|| {
                            el().px(7.0)
                                .py(2.0)
                                .radius(999.0)
                                .shrink_by(0.0)
                                .fill(palette.pill_bg)
                                .child(text("OTP").font(pill_style).color(palette.pill_fg))
                        })),
                    );
                }
                content = content.child(list);
            }

            let actions_row = row()
                .key("deadbolt-actions")
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    el().key("deadbolt-generate-btn")
                        .role("button")
                        .px(10.0)
                        .py(6.0)
                        .radius(7.0)
                        .continuous_corners()
                        .fill(palette.well)
                        .border(1.0, palette.border_subtle)
                        .hover_fill(palette.surface_hover)
                        .press_fill(palette.surface_press)
                        .press_scale(0.96)
                        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                            app.trigger_deadbolt_generate();
                        })
                        .child(
                            text("Generate password (g)")
                                .font(btn_style)
                                .color(palette.fg),
                        ),
                )
                .children((!picker.logins.is_empty()).then(|| {
                    el().key("deadbolt-copy-otp-btn")
                        .role("button")
                        .px(10.0)
                        .py(6.0)
                        .radius(7.0)
                        .continuous_corners()
                        .fill(palette.well)
                        .border(1.0, palette.border_subtle)
                        .hover_fill(palette.surface_hover)
                        .press_fill(palette.surface_press)
                        .press_scale(0.96)
                        .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                            if let Some(login) =
                                app.deadbolt_picker.logins.get(app.deadbolt_picker.selected)
                            {
                                let lref = login.login_ref.clone();
                                app.trigger_deadbolt_fill(&lref, true);
                            }
                        })
                        .child(text("Copy OTP (c)").font(btn_style).color(palette.fg))
                }));
            content = content.child(actions_row);
        }
        VaultStatus::Locked { touch_id_ready } => {
            let btn_label = if *touch_id_ready {
                "Unlock with Touch ID"
            } else {
                "Open Deadbolt"
            };
            content = content.child(
                col()
                    .key("deadbolt-locked")
                    .w_full()
                    .gap(10.0)
                    .child(
                        text("Deadbolt vault is locked. Unlock via Deadbolt (passphrases stay in Deadbolt).")
                            .font(body_style)
                            .color(palette.fg_muted)
                            .w_full()
                            .wrap(),
                    )
                    .child(
                        el().key("deadbolt-unlock-btn")
                            .role("button")
                            .px(12.0)
                            .py(7.0)
                            .radius(7.0)
                            .continuous_corners()
                            .fill(palette.accent)
                            .hover_brightness(1.06)
                            .press_brightness(0.94)
                            .press_scale(0.96)
                            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                app.trigger_deadbolt_unlock();
                            })
                            .child(
                                text(btn_label)
                                    .font(btn_style)
                                    .color(palette.accent_fg),
                            ),
                    ),
            );
        }
        VaultStatus::NotRunning => {
            content = content.child(
                el().key("deadbolt-offline").child(
                    text("Deadbolt daemon is not running. Launch Deadbolt to enable autofill.")
                        .font(body_style)
                        .color(palette.fg_muted)
                        .w_full()
                        .wrap(),
                ),
            );
        }
        VaultStatus::ProtocolMismatch { expected, found } => {
            content = content.child(
                el().key("deadbolt-mismatch").child(
                    text(format!(
                        "Deadbolt protocol mismatch (expected v{expected}, found v{found})."
                    ))
                    .font(body_style)
                    .color(palette.danger)
                    .w_full()
                    .wrap(),
                ),
            );
        }
    }

    let dialog = chrome::apply_modal_surface(
        col()
            .key("deadbolt-picker-dialog")
            .role("dialog")
            .w(440.0)
            .max_w(440.0)
            .max_h(390.0)
            .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
                app.close_deadbolt_picker();
            })
            .child(header)
            .child(chrome::hairline_h(palette))
            .child(content),
        palette,
    );

    col()
        .key("deadbolt-picker-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(palette.scrim)
        .child(dialog)
}

/// Non-blocking top banner rendered inside a Slat when `LoginSubmitted` finds a new/changed credential.
pub fn render_save_banner(banner: &SaveLoginBanner, palette: &ThemePalette) -> El {
    let title_style = palette.text_style(12.0, 600.0, Family::Sans);
    let btn_style = palette.text_style(11.5, 600.0, Family::Sans);
    let mono_style = palette.text_style(11.0, 450.0, Family::Mono);
    let action_label = if banner.existing_login_ref.is_some() {
        "Update password in Deadbolt?"
    } else {
        "Save login in Deadbolt?"
    };
    let who = if banner.username.is_empty() {
        banner.origin.clone()
    } else {
        format!("{} ({})", banner.username, banner.origin)
    };

    row()
        .key(format!("deadbolt-save-banner-{}", banner.slat_id.0))
        .w_full()
        .min_w(0.0)
        .px(12.0)
        .py(7.0)
        .gap(8.0)
        .center_y()
        .clip_soft(0.0)
        .fill(palette.surface_active)
        .border_sides([0.0, 0.0, 1.0, 0.0], palette.border_subtle)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(action_label)
                        .font(title_style)
                        .color(palette.fg)
                        .truncate(),
                )
                .child(
                    text(who)
                        .font(mono_style)
                        .color(palette.fg_muted)
                        .truncate(),
                ),
        )
        .child(
            el().key("deadbolt-save-confirm")
                .role("button")
                .px(10.0)
                .py(5.0)
                .radius(6.0)
                .continuous_corners()
                .shrink_by(0.0)
                .fill(palette.accent)
                .hover_brightness(1.06)
                .press_brightness(0.94)
                .press_scale(0.96)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.confirm_save_login_banner();
                })
                .child(
                    text(if banner.existing_login_ref.is_some() {
                        "Update"
                    } else {
                        "Save"
                    })
                    .font(btn_style)
                    .color(palette.accent_fg),
                ),
        )
        .child(
            el().key("deadbolt-save-dismiss")
                .role("button")
                .px(8.0)
                .py(5.0)
                .radius(6.0)
                .continuous_corners()
                .shrink_by(0.0)
                .fill(palette.surface)
                .border(1.0, palette.border_subtle)
                .hover_fill(palette.surface_hover)
                .press_fill(palette.surface_press)
                .press_scale(0.96)
                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                    app.save_banner = None;
                    if app.input_mode == InputMode::DeadboltPicker && !app.deadbolt_picker.open {
                        app.input_mode = InputMode::Normal;
                    }
                })
                .child(text("Dismiss").font(btn_style).color(palette.fg_muted)),
        )
}
