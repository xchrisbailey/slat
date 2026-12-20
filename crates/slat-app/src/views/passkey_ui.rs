//! Native Rune modal prompt for WebAuthn Passkey registration and sign-in via Deadbolt.

use crate::state::SlatApp;
use crate::theme::ThemePalette;
use crate::views::chrome;
use rune::{Color, El, Family, ScrollSpec, Tx, col, el, row, text};
use slat_deadbolt::{PasskeySummary, PasskeyVerify, VaultStatus};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasskeyPromptKind {
    Create {
        user_id: String,
        user_name: String,
        user_display_name: String,
        exclude: Vec<String>,
    },
    Get {
        allow: Option<Vec<Option<String>>>,
        passkeys: Vec<PasskeySummary>,
    },
}

#[derive(Debug, Clone)]
pub struct PasskeyPromptState {
    pub open: bool,
    pub slat_id: Option<slat_core::SlatId>,
    pub request_id: u64,
    pub origin: String,
    pub rp_id: Option<String>,
    pub effective_rp_id: String,
    pub challenge: String,
    pub verify: PasskeyVerify,
    pub selected: usize,
    pub loading: bool,
    pub busy: bool,
    pub can_verify: bool,
    pub error: Option<String>,
    pub kind: PasskeyPromptKind,
}

impl Default for PasskeyPromptState {
    fn default() -> Self {
        Self {
            open: false,
            slat_id: None,
            request_id: 0,
            origin: String::new(),
            rp_id: None,
            effective_rp_id: String::new(),
            challenge: String::new(),
            verify: PasskeyVerify::Preferred,
            selected: 0,
            loading: false,
            busy: false,
            can_verify: true,
            error: None,
            kind: PasskeyPromptKind::Get {
                allow: None,
                passkeys: Vec::new(),
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct PendingConditionalPasskey {
    pub slat_id: slat_core::SlatId,
    pub request_id: u64,
    pub origin: String,
    pub rp_id: Option<String>,
    pub effective_rp_id: String,
    pub challenge: String,
    pub allow: Option<Vec<Option<String>>>,
    pub verify: PasskeyVerify,
    pub passkeys: Vec<PasskeySummary>,
    pub loaded: bool,
}

pub fn render_prompt(state: &SlatApp, palette: &ThemePalette, win_w: f32, win_h: f32) -> El {
    let title_style = palette.title_style(14.5);
    let body_style = palette.text_style(12.5, 500.0, Family::Sans);
    let btn_style = palette.text_style(11.5, 600.0, Family::Sans);
    let mono_style = palette.text_style(11.0, 500.0, Family::Mono);
    let pill_style = palette.text_style(10.0, 600.0, Family::Sans);

    let prompt = &state.passkey_prompt;
    let dialog_w = (win_w - 48.0).clamp(320.0, 460.0);
    let dialog_max_h = (win_h - 96.0).clamp(220.0, 430.0);

    let title_text = match &prompt.kind {
        PasskeyPromptKind::Create { .. } => "Create Passkey in Deadbolt",
        PasskeyPromptKind::Get { .. } => "Sign in with Passkey",
    };

    let subtitle_text = if !prompt.effective_rp_id.is_empty() {
        prompt.effective_rp_id.clone()
    } else if !prompt.origin.is_empty() {
        prompt.origin.clone()
    } else {
        "Deadbolt Passkey".to_string()
    };

    let header = row()
        .key("passkey-prompt-header")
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
                    el().w_full().min_w(0.0).clip_x().child(
                        text(title_text)
                            .font(title_style)
                            .color(palette.fg)
                            .truncate(),
                    ),
                )
                .child(
                    el().w_full().min_w(0.0).clip_x().child(
                        text(subtitle_text)
                            .font(mono_style)
                            .color(palette.fg_subtle)
                            .truncate(),
                    ),
                ),
        )
        .child(chrome::close_button(
            "passkey-prompt-close",
            palette,
            |app, _tx| app.cancel_passkey_prompt(),
        ));

    let mut content = col()
        .key("passkey-prompt-content")
        .w_full()
        .min_w(0.0)
        .px(16.0)
        .py(12.0)
        .gap(10.0);

    if let Some(ref err) = prompt.error {
        content = content.child(
            el().key("passkey-prompt-err")
                .w_full()
                .min_w(0.0)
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

    match &state.vault_status {
        VaultStatus::Ready => {
            if prompt.verify == PasskeyVerify::Required && !prompt.can_verify && !prompt.loading {
                content = content.child(
                    el().key("passkey-touchid-warn")
                        .w_full()
                        .min_w(0.0)
                        .padding(9.0)
                        .radius(8.0)
                        .continuous_corners()
                        .fill(palette.warning_soft)
                        .child(
                            text("This site requires Touch ID verification. Run `deadbolt touchid on` if Touch ID is not yet enabled.")
                                .font(body_style)
                                .color(palette.warning)
                                .w_full()
                                .wrap(),
                        ),
                );
            }

            match &prompt.kind {
                PasskeyPromptKind::Create {
                    user_name,
                    user_display_name,
                    ..
                } => {
                    let display = if !user_display_name.is_empty() && user_display_name != user_name
                    {
                        format!("{user_display_name} ({user_name})")
                    } else if !user_name.is_empty() {
                        user_name.clone()
                    } else {
                        "New account passkey".to_string()
                    };

                    content =
                        content.child(
                            col()
                                .key("passkey-create-card")
                                .w_full()
                                .min_w(0.0)
                                .padding(11.0)
                                .gap(4.0)
                                .radius(9.0)
                                .continuous_corners()
                                .fill(palette.card_bg)
                                .border(1.0, palette.border_subtle)
                                .child(el().w_full().min_w(0.0).clip_x().child(
                                    text(display).font(body_style).color(palette.fg).truncate(),
                                ))
                                .child(
                                    text("Saves a synced ES256 passkey directly in Deadbolt.")
                                        .font(mono_style)
                                        .color(palette.fg_subtle)
                                        .w_full()
                                        .wrap(),
                                ),
                        );

                    let primary_label = if prompt.busy {
                        "Waiting for Touch ID..."
                    } else {
                        "Create Passkey (Enter)"
                    };

                    let actions = row()
                        .key("passkey-create-actions")
                        .w_full()
                        .min_w(0.0)
                        .gap(6.0)
                        .center_y()
                        .child(
                            el().key("passkey-create-confirm-btn")
                                .role("button")
                                .px(11.0)
                                .py(6.5)
                                .radius(7.0)
                                .continuous_corners()
                                .shrink_by(0.0)
                                .fill(palette.accent)
                                .hover_brightness(1.06)
                                .press_brightness(0.94)
                                .press_scale(0.96)
                                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                    app.confirm_passkey_prompt();
                                })
                                .child(
                                    text(primary_label).font(btn_style).color(palette.accent_fg),
                                ),
                        )
                        .child(
                            el().key("passkey-fallback-btn")
                                .role("button")
                                .px(9.0)
                                .py(6.5)
                                .radius(7.0)
                                .continuous_corners()
                                .shrink_by(0.0)
                                .fill(palette.well)
                                .border(1.0, palette.border_subtle)
                                .hover_fill(palette.surface_hover)
                                .press_fill(palette.surface_press)
                                .press_scale(0.96)
                                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                    app.fallback_passkey_prompt();
                                })
                                .child(text("Browser").font(btn_style).color(palette.fg_muted)),
                        )
                        .child(
                            el().key("passkey-cancel-btn")
                                .role("button")
                                .px(9.0)
                                .py(6.5)
                                .radius(7.0)
                                .continuous_corners()
                                .shrink_by(0.0)
                                .fill(palette.well)
                                .border(1.0, palette.border_subtle)
                                .hover_fill(palette.surface_hover)
                                .press_fill(palette.surface_press)
                                .press_scale(0.96)
                                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                    app.cancel_passkey_prompt();
                                })
                                .child(text("Cancel (Esc)").font(btn_style).color(palette.fg)),
                        );
                    content = content.child(actions);
                }
                PasskeyPromptKind::Get { passkeys, .. } => {
                    if prompt.loading {
                        content = content.child(
                            el().key("passkey-get-loading").child(
                                text("Loading passkeys from Deadbolt...")
                                    .font(body_style)
                                    .color(palette.fg_muted),
                            ),
                        );
                    } else if passkeys.is_empty() {
                        content = content
                            .child(
                                el().key("passkey-get-empty").child(
                                    text("No matching passkey saved in Deadbolt for this site.")
                                        .font(body_style)
                                        .color(palette.fg_muted)
                                        .w_full()
                                        .wrap(),
                                ),
                            )
                            .child(
                                row()
                                    .key("passkey-get-empty-actions")
                                    .w_full()
                                    .min_w(0.0)
                                    .gap(6.0)
                                    .child(
                                        el().key("passkey-get-fallback-btn")
                                            .role("button")
                                            .px(10.0)
                                            .py(6.5)
                                            .radius(7.0)
                                            .continuous_corners()
                                            .shrink_by(0.0)
                                            .fill(palette.well)
                                            .border(1.0, palette.border_subtle)
                                            .hover_fill(palette.surface_hover)
                                            .press_fill(palette.surface_press)
                                            .press_scale(0.96)
                                            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                                app.fallback_passkey_prompt();
                                            })
                                            .child(
                                                text("Use Browser WebAuthn")
                                                    .font(btn_style)
                                                    .color(palette.fg),
                                            ),
                                    )
                                    .child(
                                        el().key("passkey-get-cancel-btn")
                                            .role("button")
                                            .px(10.0)
                                            .py(6.5)
                                            .radius(7.0)
                                            .continuous_corners()
                                            .shrink_by(0.0)
                                            .fill(palette.well)
                                            .border(1.0, palette.border_subtle)
                                            .hover_fill(palette.surface_hover)
                                            .press_fill(palette.surface_press)
                                            .press_scale(0.96)
                                            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                                app.cancel_passkey_prompt();
                                            })
                                            .child(
                                                text("Cancel (Esc)")
                                                    .font(btn_style)
                                                    .color(palette.fg),
                                            ),
                                    ),
                            );
                    } else {
                        let list_max_h = (dialog_max_h - 170.0).max(110.0);
                        let mut list = col()
                            .key("passkey-list")
                            .role("listbox")
                            .w_full()
                            .min_w(0.0)
                            .max_h(list_max_h)
                            .gap(3.0)
                            .scroll(ScrollSpec::default());
                        let sel = prompt.selected.min(passkeys.len().saturating_sub(1));
                        for (idx, pk) in passkeys.iter().enumerate() {
                            let is_sel = idx == sel;
                            let pk_ref = pk.passkey_ref.clone();
                            let title = pk
                                .username
                                .clone()
                                .filter(|u| !u.is_empty())
                                .unwrap_or_else(|| "Passkey".to_string());
                            let sub = match &pk.created {
                                Some(date) => format!("{} · {}", pk.vault, date),
                                None => pk.vault.clone(),
                            };
                            let mut item = row()
                                .key(format!("passkey-row-{idx}"))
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
                                    app.passkey_prompt.selected = idx;
                                    app.trigger_passkey_get_ref(&pk_ref);
                                })
                                .child(
                                    col()
                                        .grow(1.0)
                                        .min_w(0.0)
                                        .gap(1.0)
                                        .child(
                                            text(title)
                                                .font(body_style)
                                                .color(palette.fg)
                                                .truncate(),
                                        )
                                        .child(
                                            text(sub)
                                                .font(mono_style)
                                                .color(palette.fg_subtle)
                                                .truncate(),
                                        ),
                                )
                                .child(
                                    el().px(7.0)
                                        .py(2.0)
                                        .radius(999.0)
                                        .shrink_by(0.0)
                                        .fill(palette.pill_bg)
                                        .child(
                                            text("PASSKEY").font(pill_style).color(palette.pill_fg),
                                        ),
                                ),
                            );
                        }
                        content = content.child(list);
                        if prompt.busy {
                            content = content.child(
                                el().key("passkey-busy-indicator").child(
                                    text("Waiting for Touch ID...")
                                        .font(mono_style)
                                        .color(palette.accent),
                                ),
                            );
                        }
                    }
                }
            }
        }
        VaultStatus::Locked { touch_id_ready } => {
            let btn_label = if *touch_id_ready {
                "Unlock with Touch ID (Enter)"
            } else {
                "Open Deadbolt (Enter)"
            };
            content = content
                .child(
                    el().key("passkey-locked-msg").child(
                        text("Deadbolt vault is locked. Unlock to complete the passkey request.")
                            .font(body_style)
                            .color(palette.fg_muted)
                            .w_full()
                            .wrap(),
                    ),
                )
                .child(
                    row()
                        .key("passkey-locked-actions")
                        .w_full()
                        .min_w(0.0)
                        .gap(6.0)
                        .child(
                            el().key("passkey-unlock-btn")
                                .role("button")
                                .px(11.0)
                                .py(6.5)
                                .radius(7.0)
                                .continuous_corners()
                                .shrink_by(0.0)
                                .fill(palette.accent)
                                .hover_brightness(1.06)
                                .press_brightness(0.94)
                                .press_scale(0.96)
                                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                    app.trigger_deadbolt_unlock();
                                })
                                .child(text(btn_label).font(btn_style).color(palette.accent_fg)),
                        )
                        .child(
                            el().key("passkey-locked-cancel-btn")
                                .role("button")
                                .px(9.0)
                                .py(6.5)
                                .radius(7.0)
                                .continuous_corners()
                                .shrink_by(0.0)
                                .fill(palette.well)
                                .border(1.0, palette.border_subtle)
                                .hover_fill(palette.surface_hover)
                                .press_fill(palette.surface_press)
                                .press_scale(0.96)
                                .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                    app.cancel_passkey_prompt();
                                })
                                .child(text("Cancel (Esc)").font(btn_style).color(palette.fg)),
                        ),
                );
        }
        VaultStatus::NotRunning => {
            content = content.child(
                el().key("passkey-offline-msg").child(
                    text("Deadbolt daemon is not running.")
                        .font(body_style)
                        .color(palette.fg_muted)
                        .w_full()
                        .wrap(),
                ),
            );
        }
        VaultStatus::ProtocolMismatch { expected, found } => {
            content = content.child(
                el().key("passkey-mismatch-msg").child(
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
            .key("passkey-prompt-dialog")
            .role("dialog")
            .w(dialog_w)
            .max_w(dialog_w)
            .max_h(dialog_max_h)
            .modal_tx(true, |app: &mut SlatApp, _tx: &mut Tx| {
                app.cancel_passkey_prompt();
            })
            .child(header)
            .child(chrome::hairline_h(palette))
            .child(content),
        palette,
    );

    col()
        .key("passkey-prompt-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .fill(palette.scrim)
        .child(dialog)
}
