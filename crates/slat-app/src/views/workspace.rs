//! Strip & adaptive Tile spatial workspace canvas with zero-copy `El::native_surface`.

use crate::engine_host::{pointer_event_to_host_msg, rune_mods_to_ipc, wheel_event_to_host_msg};
use crate::state::{OmnibarMode, SLAT_HEADER_HEIGHT, SlatApp};
use crate::theme::{BottomDockStyle, FocusStyle, ThemePalette};
use crate::views::{chrome, deadbolt_ui, hint_overlay};
use rune::{
    Align, Color, Drag, El, Family, MagnifyEvent, Mods, Phase, PointerEvent, SurfaceFit, Tx,
    WheelEvent, col, el, row, text,
};
use slat_core::{Action, InputMode, LayoutMode, SlatId, SlatRect};
use slat_ipc::HostMsg;
use slat_ipc::protocol::{MouseButton, PointerEventKind};

pub fn view(
    state: &SlatApp,
    palette: &ThemePalette,
    rects: &[SlatRect],
    pagination_pill: Option<&str>,
    vw: f32,
    vh: f32,
) -> El {
    let space = state.workspace.active_space();
    let title_style = palette.text_style(12.0, 500.0, Family::Sans);
    let compact_style = palette.text_style(11.0, 500.0, Family::Sans);
    let badge_style = palette.text_style(10.5, 550.0, Family::Mono);

    let mut canvas = el()
        .key("workspace-canvas")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_soft(0.0)
        .on_layout_tx(|app: &mut SlatApp, [_x, _y, w, h], tx: &mut Tx| {
            app.sync_viewport(w, h, tx.scale());
        })
        .on_wheel(|app: &mut SlatApp, ev: WheelEvent, _tx: &mut Tx| {
            // 2-finger horizontal Strip scroll (never touching 3-finger Spaceman swipes).
            if app.workspace.active_space().layout_mode == LayoutMode::Strip
                && ev.dx.abs() > ev.dy.abs() * 1.2
                && ev.dx.abs() > 0.5
                && !ev.mods.alt
            {
                app.pan_strip_horizontal(ev.dx);
                return true;
            }
            false
        });

    let mut focused_rect_for_hints = None;
    for (idx, &rect) in rects.iter().enumerate() {
        if !rect.visible {
            continue;
        }
        if rect.focused {
            focused_rect_for_hints = Some(rect);
        }
        let Some(slat) = space
            .slats
            .get(idx)
            .filter(|s| s.id == rect.slat_id)
            .or_else(|| space.slats.iter().find(|s| s.id == rect.slat_id))
        else {
            continue;
        };
        let sid = slat.id;
        let host = chrome::url_host(&slat.url);
        let is_https = slat.url.starts_with("https://");
        let title_text = if slat.title.is_empty() {
            slat.url.as_str()
        } else {
            slat.title.as_str()
        };

        let is_devtools = state.devtools_target_for(sid).is_some();
        let proto_indicator = if is_devtools {
            el().key(format!("slat-proto-{}", sid.0))
                .px(5.0)
                .py(1.0)
                .radius(999.0)
                .shrink_by(0.0)
                .fill(palette.accent_soft)
                .child(text("DEV").font(badge_style).color(palette.accent))
        } else if is_https {
            chrome::status_dot(
                if rect.focused {
                    palette.success
                } else {
                    palette.fg_subtle
                },
                6.0,
            )
            .key(format!("slat-proto-{}", sid.0))
        } else {
            el().key(format!("slat-proto-{}", sid.0))
                .px(5.0)
                .py(1.0)
                .radius(999.0)
                .shrink_by(0.0)
                .fill(palette.warning_soft)
                .child(text("HTTP").font(badge_style).color(palette.warning))
        };

        let header = row()
            .key(format!("slat-header-{}", sid.0))
            .w_full()
            .h(SLAT_HEADER_HEIGHT)
            .shrink_by(0.0)
            .px(10.0)
            .gap(7.0)
            .center_y()
            .clip_soft(0.0)
            .fill(if rect.focused {
                palette.surface
            } else {
                palette.rail_bg
            })
            .border_sides([0.0, 0.0, 1.0, 0.0], palette.border_subtle)
            .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                app.focus_slat(sid);
            })
            .child(proto_indicator)
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(5.0)
                    .center_y()
                    .clip_x()
                    .child(
                        text(title_text)
                            .font(title_style)
                            .color(if rect.focused {
                                palette.fg
                            } else {
                                palette.fg_muted
                            })
                            .truncate(),
                    )
                    .children((!host.is_empty()).then(|| {
                        row()
                            .gap(5.0)
                            .center_y()
                            .min_w(0.0)
                            .clip_x()
                            .child(text("·").font(title_style).color(palette.fg_subtle))
                            .child(
                                text(host.as_ref())
                                    .font(badge_style)
                                    .color(palette.fg_subtle)
                                    .truncate(),
                            )
                    })),
            )
            .children(
                slat.is_loading
                    .then(|| text("…").font(badge_style).color(palette.accent)),
            )
            .children((slat.blocked_count > 0).then(|| {
                el().key(format!("slat-shield-{}", sid.0))
                    .px(7.0)
                    .py(1.0)
                    .radius(999.0)
                    .shrink_by(0.0)
                    .fill(palette.well)
                    .child(
                        text(format!("{} blocked", slat.blocked_count))
                            .font(badge_style)
                            .color(palette.fg_muted),
                    )
            }))
            .child({
                let starred = state.is_url_bookmarked(&slat.url);
                el().key(format!("slat-bookmark-{}", sid.0))
                    .role("button")
                    .size(22.0, 22.0)
                    .radius(6.0)
                    .continuous_corners()
                    .center()
                    .shrink_by(0.0)
                    .fill(Color::TRANSPARENT)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press)
                    .press_scale(0.94)
                    .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                        app.toggle_bookmark_for_slat(sid);
                    })
                    .child(
                        text(if starred { "★" } else { "☆" })
                            .font(compact_style)
                            .color(if starred {
                                palette.accent
                            } else {
                                palette.fg_subtle
                            }),
                    )
            })
            .child(
                el().key(format!("slat-key-{}", sid.0))
                    .role("button")
                    .h(22.0)
                    .px(7.0)
                    .radius(6.0)
                    .continuous_corners()
                    .center()
                    .shrink_by(0.0)
                    .fill(Color::TRANSPARENT)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press)
                    .press_scale(0.94)
                    .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                        app.focus_slat(sid);
                        app.dispatch_action(Action::OpenDeadboltPicker);
                    })
                    .child(text("Key").font(compact_style).color(palette.fg_muted)),
            )
            .child(
                el().key(format!("slat-close-{}", sid.0))
                    .role("button")
                    .size(22.0, 22.0)
                    .radius(6.0)
                    .continuous_corners()
                    .center()
                    .shrink_by(0.0)
                    .fill(Color::TRANSPARENT)
                    .hover_fill(palette.surface_hover)
                    .press_fill(palette.surface_press)
                    .press_scale(0.94)
                    .on_press(move |app: &mut SlatApp, _tx: &mut Tx| {
                        app.close_slat_by_id(sid);
                    })
                    .child(text("×").font(title_style).color(palette.fg_subtle)),
            );

        let surface_el = build_surface_view(state, palette, rect, slat.crashed);

        let border_w = if rect.focused {
            match palette.focus_style {
                FocusStyle::AppleRing => 2.0,
                FocusStyle::NeonGlow | FocusStyle::AuroraRim => 1.5,
                FocusStyle::Hairline | FocusStyle::TopStripe => 1.0,
            }
        } else {
            1.0
        };

        let mut slat_box = col()
            .key(format!("slat-card-{}", sid.0))
            .pin(Some(rect.x), Some(rect.y), None, None)
            .size(rect.width.max(1.0), rect.height.max(1.0))
            .continuous_corners()
            .radius(palette.slat_radius)
            .clip_rounded(palette.slat_radius)
            .fill(palette.surface)
            .box_shadow(palette.slat_shadow(rect.focused))
            .border(
                border_w,
                if rect.focused {
                    palette.border_focus
                } else {
                    palette.border_subtle
                },
            );

        if rect.focused
            && palette.focus_style == FocusStyle::TopStripe
            && let Some(stripe) = palette.focus_stripe_color
        {
            slat_box = slat_box.child(
                el().key(format!("slat-focus-stripe-{}", sid.0))
                    .w_full()
                    .h(3.0)
                    .shrink_by(0.0)
                    .fill(stripe),
            );
        }

        slat_box = slat_box.child(header);

        if let Some(ref banner) = state.save_banner
            && banner.slat_id == sid
        {
            slat_box = slat_box.child(deadbolt_ui::render_save_banner(banner, palette));
        }

        slat_box = slat_box.child(surface_el);
        canvas = canvas.child(slat_box);
    }

    if state.input_mode == InputMode::Hint
        && let Some(focused_rect) = focused_rect_for_hints
    {
        canvas = canvas.child(hint_overlay::view(state, palette, focused_rect));
    }

    if let Some(pill) = pagination_pill {
        let pill_el = chrome::apply_floating_surface(
            el().key("tile-pagination-pill")
                .pin(None, Some(12.0), Some(14.0), None)
                .px(10.0)
                .py(5.0)
                .child(text(pill).font(badge_style).color(palette.fg_muted)),
            palette,
            999.0,
        );
        canvas = canvas.child(pill_el);
    }

    if vw >= 520.0 && vh >= 280.0 && state.input_mode != InputMode::Hint {
        match palette.bottom_dock {
            BottomDockStyle::None => {}
            BottomDockStyle::StripDots => {
                let total_dots = space.slats.len().min(7);
                let focused_idx = space
                    .focused_slat
                    .and_then(|fid| space.slats.iter().position(|s| s.id == fid))
                    .unwrap_or(0);
                let mut dots_row = row().gap(4.0).center_y().shrink_by(0.0);
                for idx in 0..total_dots {
                    let is_active = idx == focused_idx;
                    dots_row = dots_row.child(
                        el().w(if is_active { 14.0 } else { 5.5 })
                            .h(5.5)
                            .radius(999.0)
                            .shrink_by(0.0)
                            .fill(if is_active {
                                palette.accent
                            } else {
                                palette.fg_subtle.alpha(0.45)
                            }),
                    );
                }

                let dock_inner = row()
                    .key("bottom-strip-dock")
                    .px(12.0)
                    .py(5.0)
                    .gap(8.0)
                    .center_y()
                    .child(dots_row)
                    .child(chrome::hairline_v(palette, 11.0))
                    .child(
                        el().key("bottom-dock-tile-btn")
                            .role("button")
                            .px(4.0)
                            .py(1.0)
                            .radius(5.0)
                            .hover_fill(palette.surface_hover)
                            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                app.dispatch_action(Action::ToggleLayoutMode);
                            })
                            .child(
                                text(match space.layout_mode {
                                    LayoutMode::Strip => "Tile  t",
                                    LayoutMode::Tile => "Strip  t",
                                })
                                .font(compact_style)
                                .color(palette.fg_muted),
                            ),
                    )
                    .child(
                        el().key("bottom-dock-hints-btn")
                            .role("button")
                            .px(4.0)
                            .py(1.0)
                            .radius(5.0)
                            .hover_fill(palette.surface_hover)
                            .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                                app.dispatch_action(Action::EnterHintMode { new_slat: false });
                            })
                            .child(text("Hints  f").font(compact_style).color(palette.fg_muted)),
                    );

                let dock_pill = chrome::apply_floating_surface(dock_inner, palette, 999.0);
                canvas = canvas.child(
                    row()
                        .key("bottom-dock-wrap")
                        .pin(Some(0.0), None, Some(0.0), Some(12.0))
                        .justify_center()
                        .child(dock_pill),
                );
            }
            BottomDockStyle::CommandPill => {
                let dock_inner = row()
                    .key("bottom-command-dock")
                    .role("button")
                    .h(34.0)
                    .px(13.0)
                    .gap(9.0)
                    .center_y()
                    .hover_brightness(1.02)
                    .press_scale(0.985)
                    .on_press(|app: &mut SlatApp, _tx: &mut Tx| {
                        app.open_omnibar(OmnibarMode::NavigateCurrent, "");
                    })
                    .child(chrome::status_dot(palette.accent, 7.0))
                    .child(
                        text("Search, jump, or type a URL…")
                            .font(compact_style)
                            .color(palette.fg_muted),
                    )
                    .child(chrome::hairline_v(palette, 14.0))
                    .child(chrome::kbd_pill("f", palette))
                    .child(chrome::kbd_pill("t", palette))
                    .child(
                        el().px(6.0)
                            .py(2.0)
                            .radius(5.0)
                            .continuous_corners()
                            .shrink_by(0.0)
                            .fill(palette.fg)
                            .child(text("⌘K").font(badge_style).color(palette.surface)),
                    );

                let dock_pill = chrome::apply_floating_surface(dock_inner, palette, 999.0);
                canvas = canvas.child(
                    row()
                        .key("bottom-dock-wrap")
                        .pin(Some(0.0), None, Some(0.0), Some(12.0))
                        .justify_center()
                        .child(dock_pill),
                );
            }
        }
    }

    canvas
}

fn build_surface_view(
    state: &SlatApp,
    palette: &ThemePalette,
    rect: SlatRect,
    crashed: bool,
) -> El {
    let sid = rect.slat_id;
    let body = el()
        .key(format!("slat-surface-wrap-{}", sid.0))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_soft(0.0);

    if crashed {
        let msg_style = palette.text_style(13.0, 500.0, Family::Sans);
        return body.center().fill(palette.well).child(
            text("Slat renderer crashed — reloading...")
                .font(msg_style)
                .color(palette.danger),
        );
    }

    let mut content = el()
        .key(format!("slat-surface-{}", sid.0))
        .w_full()
        .h_full()
        .fill(Color::TRANSPARENT)
        .on_pointer_move_local(move |app: &mut SlatApp, ev: PointerEvent, _tx: &mut Tx| {
            let button = ev.pressing.then_some(MouseButton::Left);
            app.engine.send(pointer_event_to_host_msg(
                sid,
                PointerEventKind::Move,
                ev,
                button,
                0,
                Mods::NONE,
            ));
        })
        .on_drag(move |app: &mut SlatApp, drag: &mut Drag, _tx: &mut Tx| {
            let kind = match drag.phase {
                Phase::Down => {
                    app.focus_slat(sid);
                    PointerEventKind::Down
                }
                Phase::Move => PointerEventKind::Move,
                Phase::Up => PointerEventKind::Up,
            };
            app.engine.send(HostMsg::PointerEvent {
                slat_id: sid,
                kind,
                x: drag.x.max(0.0),
                y: drag.y.max(0.0),
                button: Some(MouseButton::Left),
                click_count: drag.clicks.max(1),
                modifiers: rune_mods_to_ipc(drag.press_mods),
            });
        })
        .on_secondary_press_local(move |app: &mut SlatApp, ev: PointerEvent, _tx: &mut Tx| {
            app.focus_slat(sid);
            let x = ev.x.max(0.0);
            let y = ev.y.max(0.0);
            app.engine.send(HostMsg::PointerEvent {
                slat_id: sid,
                kind: PointerEventKind::Down,
                x,
                y,
                button: Some(MouseButton::Right),
                click_count: 1,
                modifiers: slat_core::Modifiers::default(),
            });
            app.engine.send(HostMsg::PointerEvent {
                slat_id: sid,
                kind: PointerEventKind::Up,
                x,
                y,
                button: Some(MouseButton::Right),
                click_count: 1,
                modifiers: slat_core::Modifiers::default(),
            });
        })
        .on_hover_change(move |app: &mut SlatApp, inside: bool, _tx: &mut Tx| {
            if !inside {
                app.engine.send(HostMsg::PointerEvent {
                    slat_id: sid,
                    kind: PointerEventKind::Leave,
                    x: 0.0,
                    y: 0.0,
                    button: None,
                    click_count: 0,
                    modifiers: slat_core::Modifiers::default(),
                });
            }
        })
        .on_wheel(move |app: &mut SlatApp, ev: WheelEvent, _tx: &mut Tx| {
            if app.workspace.active_space().layout_mode == LayoutMode::Strip
                && ev.dx.abs() > ev.dy.abs() * 1.2
                && ev.dx.abs() > 0.5
                && !ev.mods.alt
            {
                return false;
            }
            app.engine.send(wheel_event_to_host_msg(sid, ev));
            true
        })
        .on_magnify(move |app: &mut SlatApp, ev: MagnifyEvent, _tx: &mut Tx| {
            let zoom_delta = ev.delta as f64;
            if let Some(slat) = app.workspace.slat_mut(sid) {
                slat.zoom_level = (slat.zoom_level + zoom_delta).clamp(-3.0, 3.0);
                app.engine.send(HostMsg::SetZoom {
                    slat_id: sid,
                    zoom_level: slat.zoom_level,
                });
            }
            true
        });

    if let Some(existing) = lookup_registered_surface(state, sid) {
        content = content
            .native_surface(&existing, SurfaceFit::Fill)
            .surface_anchor(Align::Start, Align::Start)
            .surface_unscaled(true);
    }

    body.child(content)
}

fn lookup_registered_surface(state: &SlatApp, sid: SlatId) -> Option<rune::NativeSurface> {
    state.surfaces.get(&sid).cloned()
}
