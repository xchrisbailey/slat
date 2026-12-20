//! Compact top HUD rail (~32 pt) for Spaces, layout mode, Vault status, and InputMode.

use crate::state::{SPACE_RAIL_HEIGHT, SlatApp};
use crate::theme::ThemePalette;
use rune::{Color, El, Family, Mods, TextStyle, Tx, el, row, text};
use slat_core::{Action, InputMode, LayoutMode};
use slat_deadbolt::VaultStatus;

pub fn view(state: &SlatApp, palette: &ThemePalette, titlebar_inset: f32) -> El {
    let label_style = TextStyle::new(12.0, 500.0).family(Family::Sans);
    let badge_style = TextStyle::new(10.5, 600.0).family(Family::Mono);

    let mut spaces_row = row()
        .key("space-pills")
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .center_y()
        .clip_soft(0.0);
    for (idx, space) in state.workspace.spaces.iter().enumerate() {
        let active = space.id == state.workspace.active_space;
        let sid = space.id;
        let badge_num = idx + 1;
        let mut pill = row()
            .key(format!("space-pill-{}", space.id.0))
            .role("button")
            .h(22.0)
            .px(8.0)
            .gap(5.0)
            .radius(6.0)
            .center_y()
            .shrink_by(0.0)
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
                    palette.border
                },
            )
            .on_press_with(Mods::NONE, move |app: &mut SlatApp, _tx: &mut Tx| {
                app.switch_space_id(sid);
            })
            .child(
                text(format!("{badge_num}"))
                    .font(badge_style)
                    .color(if active {
                        palette.accent
                    } else {
                        palette.fg_subtle
                    }),
            )
            .child(text(space.name.clone()).font(label_style).color(if active {
                palette.fg
            } else {
                palette.fg_muted
            }));
        if let Some(cid) = space.container.badge_label() {
            pill = pill.child(text(format!("[{cid}]")).font(badge_style).color(if active {
                palette.accent
            } else {
                palette.fg_subtle
            }));
        }
        let pill = pill.child(
            text(format!("{}", space.slats.len()))
                .font(badge_style)
                .color(palette.fg_subtle),
        );
        spaces_row = spaces_row.child(pill);
    }

    let layout_label = match state.workspace.active_space().layout_mode {
        LayoutMode::Strip => "Strip",
        LayoutMode::Tile => "Tile",
    };
    let layout_pill = el()
        .key("layout-mode-pill")
        .role("button")
        .h(22.0)
        .px(8.0)
        .radius(6.0)
        .center()
        .shrink_by(0.0)
        .fill(palette.surface)
        .border(1.0, palette.border)
        .on_press_with(Mods::NONE, |app: &mut SlatApp, _tx: &mut Tx| {
            app.dispatch_action(Action::ToggleLayoutMode);
        })
        .child(text(layout_label).font(badge_style).color(palette.fg));

    let (vault_text, vault_color) = match &state.vault_status {
        VaultStatus::Ready => ("Vault: Ready", palette.success),
        VaultStatus::Locked { touch_id_ready } => {
            if *touch_id_ready {
                ("Vault: Touch ID", palette.warning)
            } else {
                ("Vault: Locked", palette.warning)
            }
        }
        VaultStatus::NotRunning => ("Vault: Offline", palette.fg_subtle),
        VaultStatus::ProtocolMismatch { .. } => ("Vault: Mismatch", palette.danger),
    };
    let vault_pill = el()
        .key("vault-status-pill")
        .role("button")
        .h(22.0)
        .px(8.0)
        .radius(6.0)
        .center()
        .shrink_by(0.0)
        .fill(palette.surface)
        .border(1.0, palette.border)
        .on_press_with(Mods::NONE, |app: &mut SlatApp, _tx: &mut Tx| {
            app.dispatch_action(Action::OpenDeadboltPicker);
        })
        .child(text(vault_text).font(badge_style).color(vault_color));

    let mode_color = match state.input_mode {
        InputMode::PassThrough => palette.warning,
        InputMode::Hint => palette.accent,
        InputMode::WebInput => palette.success,
        _ => palette.fg_muted,
    };
    let mode_pill = el()
        .key("input-mode-pill")
        .h(22.0)
        .px(8.0)
        .radius(6.0)
        .center()
        .shrink_by(0.0)
        .fill(palette.well)
        .border(1.0, palette.border)
        .child(
            text(state.input_mode.label())
                .font(badge_style)
                .color(mode_color),
        );

    let settings_pill = el()
        .key("settings-pill")
        .role("button")
        .h(22.0)
        .px(7.0)
        .radius(6.0)
        .center()
        .shrink_by(0.0)
        .fill(if state.settings.open {
            palette.surface_active
        } else {
            palette.well
        })
        .border(
            1.0,
            if state.settings.open {
                palette.accent
            } else {
                palette.border
            },
        )
        .on_press_with(Mods::NONE, |app: &mut SlatApp, _tx: &mut Tx| {
            app.toggle_settings();
        })
        .child(
            text("Settings")
                .font(badge_style)
                .color(if state.settings.open {
                    palette.accent
                } else {
                    palette.fg_muted
                }),
        );

    let help_pill = el()
        .key("help-pill")
        .role("button")
        .h(22.0)
        .px(7.0)
        .radius(6.0)
        .center()
        .shrink_by(0.0)
        .fill(if state.help_open {
            palette.surface_active
        } else {
            palette.well
        })
        .border(
            1.0,
            if state.help_open {
                palette.accent
            } else {
                palette.border
            },
        )
        .on_press_with(Mods::NONE, |app: &mut SlatApp, _tx: &mut Tx| {
            app.toggle_help();
        })
        .child(text("?").font(badge_style).color(if state.help_open {
            palette.accent
        } else {
            palette.fg_muted
        }));

    let mut right_pills = row().gap(6.0).center_y().shrink_by(0.0);
    if let Some(ref notice) = state.status_notice {
        right_pills = right_pills.child(
            el().key("status-notice").max_w(220.0).clip_x().child(
                text(notice.clone())
                    .font(label_style)
                    .color(palette.fg_muted)
                    .truncate(),
            ),
        );
    }
    right_pills = right_pills
        .child(layout_pill)
        .child(vault_pill)
        .child(mode_pill)
        .child(settings_pill)
        .child(help_pill);

    let left_pad = if titlebar_inset > 0.0 {
        titlebar_inset + 12.0
    } else {
        10.0
    };

    row()
        .key("space-rail")
        .w_full()
        .h(SPACE_RAIL_HEIGHT)
        .shrink_by(0.0)
        .pl(left_pad)
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .window_drag()
        .fill(palette.rail_bg)
        .border_sides([0.0, 0.0, 1.0, 0.0], palette.border)
        .clip_soft(0.0)
        .child(spaces_row)
        .child(right_pills)
}
