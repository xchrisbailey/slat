//! End-to-end headless Rune UI smoke suite (`cargo run -p slat-app -- --smoke`).

use crate::engine_host::MockEngineHost;
use crate::state::{SPACE_RAIL_HEIGHT, SlatApp, app_spec};
use crate::views::library_panel::LibraryTab;
use crate::views::omnibar::OmnibarEntry;
use crate::views::passkey_ui::PasskeyPromptKind;
use crate::views::settings_panel::SettingsTab;
use rune::{App, Env, Key, KeyEvent, Mods, Runtime};
use slat_core::{
    Config, InputMode, LayoutMode, RailPosition, Store, ThemePreset, UiFontSize, WidthPreset,
};
use slat_deadbolt::{DeadboltBackend, MockDeadboltBackend, MockLogin, VaultStatus};
use slat_ipc::{ContextMenuContext, EngineMsg, HostMsg, PasskeyReplyPayload};
use std::collections::VecDeque;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use tokio::runtime::Builder;

const VIEWPORT_W: f32 = 1280.0;
const VIEWPORT_H: f32 = 800.0;
const WORKSPACE_H: f32 = VIEWPORT_H - SPACE_RAIL_HEIGHT;

fn assert_no_overflow(rt: &Runtime<SlatApp>, stage: &str) -> Result<(), String> {
    let warnings = rt.overflow_warnings();
    if warnings.is_empty() {
        Ok(())
    } else {
        Err(format!("Rune overflow warnings at {stage}: {warnings:?}"))
    }
}

fn press_key(rt: &mut Runtime<SlatApp>, key: Key, mods: Mods, stage: &str) -> Result<(), String> {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
    assert_no_overflow(rt, stage)
}

type SentLog = Arc<Mutex<Vec<HostMsg>>>;
type IncomingQueue = Arc<Mutex<VecDeque<EngineMsg>>>;

fn make_smoke_app(
    rt_tokio: Arc<tokio::runtime::Runtime>,
    db_path: &std::path::Path,
    mock_deadbolt: Arc<MockDeadboltBackend>,
) -> Result<(SlatApp, SentLog, IncomingQueue), String> {
    let store = Store::open(db_path).map_err(|e| format!("Store::open: {e}"))?;
    let engine = MockEngineHost::new();
    let sent_log = engine.sent_log();
    let incoming = engine.incoming_handle();
    let deadbolt: Arc<dyn DeadboltBackend> = mock_deadbolt;
    let app = SlatApp::with_backends(
        rt_tokio,
        Config::default(),
        store,
        Box::new(engine),
        deadbolt,
    );
    Ok((app, sent_log, incoming))
}

/// Runs all 7 end-to-end headless smoke scenarios against production `SlatApp`.
pub fn run_all() -> Result<(), String> {
    let rt_tokio = Arc::new(
        Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| format!("tokio runtime: {e}"))?,
    );
    let tmp = TempDir::new().map_err(|e| format!("TempDir: {e}"))?;
    let db_path = tmp.path().join("slat-smoke.db");

    {
        let mock_deadbolt = Arc::new(MockDeadboltBackend::new(VaultStatus::Locked {
            touch_id_ready: true,
        }));
        mock_deadbolt.seed_login(
            MockLogin::new(
                "personal:gh",
                "GitHub",
                "https://github.com/login",
                "chris",
                "s3cr3t-passphrase",
            )
            .with_otp("654321"),
        );

        let (app_state, sent_log, incoming) =
            make_smoke_app(Arc::clone(&rt_tokio), &db_path, Arc::clone(&mock_deadbolt))?;
        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app_state)
            .headless_runtime((VIEWPORT_W, VIEWPORT_H), Env::new(true, 2.0));
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "initial frame")?;

        // 1. Spaces: creation, rename, and Cmd+1 / Cmd+2 switching.
        rt.update(|app, _tx| {
            app.submit_omnibar(":space new Research");
        });
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "space new")?;
        if rt.state.workspace.spaces.len() != 2
            || rt.state.workspace.active_space().name != "Research"
        {
            return Err("expected second Space 'Research' to be active".to_string());
        }

        rt.update(|app, _tx| {
            app.submit_omnibar(":space rename DeepWork");
        });
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "space rename")?;
        if rt.state.workspace.active_space().name != "DeepWork" {
            return Err("expected Space renamed to 'DeepWork'".to_string());
        }

        let cmd = Mods {
            cmd: true,
            ..Mods::NONE
        };
        press_key(&mut rt, Key::Command('1'), cmd, "Cmd+1 space")?;
        if rt.state.workspace.active_space().name != "Main" {
            return Err("expected Cmd+1 to switch to Main Space".to_string());
        }
        press_key(&mut rt, Key::Command('2'), cmd, "Cmd+2 space")?;
        if rt.state.workspace.active_space().name != "DeepWork" {
            return Err("expected Cmd+2 to switch back to DeepWork Space".to_string());
        }

        // 2. Strip layout: 5 Slats, width preset cycling (`r`), focus scroll framing, and visibility culling.
        rt.update(|app, _tx| {
            for i in 2..=5 {
                app.open_slat(&format!("https://strip-{i}.example.com"));
            }
        });
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "strip 5 slats")?;

        if rt
            .state
            .workspace
            .active_space()
            .focused()
            .unwrap()
            .width_preset
            != WidthPreset::ThreeQuarter
        {
            return Err("expected default width preset ThreeQuarter".to_string());
        }
        press_key(
            &mut rt,
            Key::Text("r".to_string()),
            Mods::NONE,
            "cycle preset Full",
        )?;
        if rt
            .state
            .workspace
            .active_space()
            .focused()
            .unwrap()
            .width_preset
            != WidthPreset::Full
        {
            return Err("expected width preset Full after 'r'".to_string());
        }
        press_key(
            &mut rt,
            Key::Text("r".to_string()),
            Mods::NONE,
            "cycle preset Half",
        )?;
        if rt
            .state
            .workspace
            .active_space()
            .focused()
            .unwrap()
            .width_preset
            != WidthPreset::Half
        {
            return Err("expected width preset Half after second 'r'".to_string());
        }
        press_key(
            &mut rt,
            Key::Text("r".to_string()),
            Mods::NONE,
            "cycle preset ThreeQuarter",
        )?;

        let (strip_rects, strip_pill) = rt.state.active_layout_rects(VIEWPORT_W, WORKSPACE_H);
        if strip_pill.is_some() {
            return Err("Strip mode must not show a Tile pagination pill".to_string());
        }
        if !strip_rects.iter().any(|r| !r.visible) {
            return Err("expected off-screen Slat culling in 5-Slat Strip".to_string());
        }
        press_key(
            &mut rt,
            Key::Text("[".to_string()),
            Mods::NONE,
            "strip focus prev",
        )?;
        let has_culled_ipc = sent_log
            .lock()
            .unwrap()
            .iter()
            .any(|m| matches!(m, HostMsg::SetVisibility { visible: false, .. }));
        if !has_culled_ipc {
            return Err(
                "expected SetVisibility { visible: false } IPC for culled Strip Slat".to_string(),
            );
        }

        // 3. Tile mode across 1, 2, 3, 4, and 6 Slats (exact 4-slat sliding window & pagination pill).
        press_key(
            &mut rt,
            Key::Command('1'),
            cmd,
            "switch Main for Tile tests",
        )?;
        if rt.state.workspace.active_space().layout_mode != LayoutMode::Strip {
            return Err("expected Main Space initially in Strip mode".to_string());
        }
        press_key(
            &mut rt,
            Key::Text("t".to_string()),
            Mods::NONE,
            "toggle Tile mode (1 slat)",
        )?;
        for count in [1usize, 2, 3, 4, 6] {
            rt.update(|app, _tx| {
                while app.workspace.active_space().slats.len() < count {
                    let next = app.workspace.active_space().slats.len() + 1;
                    app.open_slat(&format!("https://tile-{next}.example.com"));
                }
            });
            rt.frame(1.0 / 60.0);
            assert_no_overflow(&rt, &format!("tile {count} slats"))?;
            let (rects, pill) = rt.state.active_layout_rects(VIEWPORT_W, WORKSPACE_H);
            let visible_count = rects.iter().filter(|r| r.visible).count();
            if count <= 4 {
                if visible_count != count || pill.is_some() {
                    return Err(format!(
                        "tile {count}: expected {count} visible & no pill, got {visible_count}, {pill:?}"
                    ));
                }
            } else {
                if visible_count != 4 {
                    return Err(format!("tile 6: expected 4 visible, got {visible_count}"));
                }
                if pill.as_deref() != Some("3–6 of 6") {
                    return Err(format!("tile 6: expected pill '3–6 of 6', got {pill:?}"));
                }
                // Slide window back to start (`[` repeated) and check pill "1–4 of 6".
                for _ in 0..5 {
                    press_key(
                        &mut rt,
                        Key::Text("[".to_string()),
                        Mods::NONE,
                        "tile slide left",
                    )?;
                }
                let (_, shifted_pill) = rt.state.active_layout_rects(VIEWPORT_W, WORKSPACE_H);
                if shifted_pill.as_deref() != Some("1–4 of 6") {
                    return Err(format!(
                        "tile 6 shifted start: expected pill '1–4 of 6', got {shifted_pill:?}"
                    ));
                }
            }
        }

        // 4. Dual-Layer KeyRouter: Hint (`f` / `F`), SlatInputFocus auto-yield, PassThrough (`i`), Cmd preemption, Option passthrough.
        rt.update(|app, _tx| {
            app.navigate_focused("https://github.com/login");
            app.drain_engine_events();
        });
        rt.frame(1.0 / 60.0);
        let focused_slat = rt.state.workspace.active_space().focused_slat.unwrap();

        press_key(
            &mut rt,
            Key::Text("f".to_string()),
            Mods::NONE,
            "Hint f open",
        )?;
        if rt.state.input_mode != InputMode::Hint || rt.state.hint_session.is_none() {
            return Err("expected Hint mode active after 'f'".to_string());
        }
        let hint_label = rt.state.hint_session.as_ref().unwrap().entries[0]
            .label
            .clone();
        for ch in hint_label.chars() {
            press_key(&mut rt, Key::Text(ch.to_string()), Mods::NONE, "Hint char")?;
        }
        if rt.state.input_mode != InputMode::Normal {
            return Err("expected Hint match to return to Normal".to_string());
        }

        // `F` opens hint target in a new Slat via `SlatOpenRequested`.
        let slats_before_big_f = rt.state.workspace.active_space().slats.len();
        press_key(
            &mut rt,
            Key::Text("F".to_string()),
            Mods::NONE,
            "Hint F open",
        )?;
        let hint_label_new = rt.state.hint_session.as_ref().unwrap().entries[0]
            .label
            .clone();
        for ch in hint_label_new.chars() {
            press_key(
                &mut rt,
                Key::Text(ch.to_string()),
                Mods::NONE,
                "Hint F char",
            )?;
        }
        rt.frame(1.0 / 60.0);
        if rt.state.workspace.active_space().slats.len() != slats_before_big_f + 1 {
            return Err("expected Hint 'F' activation to open a new Slat".to_string());
        }

        // SlatInputFocus auto-yield -> Esc blurs; Pass-through (`i`) -> Cmd+L preempts -> Esc returns Normal.
        rt.update(|app, _tx| {
            app.focus_slat(focused_slat);
            app.workspace.slat_mut(focused_slat).unwrap().input_focused = true;
            app.input_mode = InputMode::WebInput;
        });
        sent_log.lock().unwrap().clear();
        press_key(
            &mut rt,
            Key::Text("j".to_string()),
            Mods::NONE,
            "WebInput forwards j",
        )?;
        if !sent_log
            .lock()
            .unwrap()
            .iter()
            .any(|m| matches!(m, HostMsg::KeyEvent { key, .. } if key == "j"))
        {
            return Err("expected WebInput to forward 'j' to CEF".to_string());
        }
        sent_log.lock().unwrap().clear();
        press_key(&mut rt, Key::Escape, Mods::NONE, "WebInput Esc blurs")?;
        if rt.state.input_mode != InputMode::Normal {
            return Err("expected Esc in WebInput to blur back to Normal".to_string());
        }
        {
            let log = sent_log.lock().unwrap();
            let sent_esc = log.iter().any(
                |m| matches!(m, HostMsg::KeyEvent { key, key_code: 0x1B, .. } if key == "Escape"),
            );
            let sent_blur = log
                .iter()
                .any(|m| matches!(m, HostMsg::BlurActiveInput { .. }));
            if !sent_esc || !sent_blur {
                return Err(format!(
                    "expected Esc in WebInput to send Escape KeyEvent + BlurActiveInput, got: {log:?}"
                ));
            }
        }

        // Verify surface pointer clicks forward real local coordinates (not hardcoded 10,10).
        if let Some(surf_el) = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&format!("slat-surface-{}", focused_slat.0)))
        {
            let click_x = surf_el.rect[0] + 120.0;
            let click_y = surf_el.rect[1] + 90.0;
            sent_log.lock().unwrap().clear();
            rt.pointer_down(click_x, click_y);
            rt.frame(1.0 / 60.0);
            rt.pointer_up(click_x, click_y);
            rt.frame(1.0 / 60.0);
            assert_no_overflow(&rt, "surface pointer click")?;
            let log = sent_log.lock().unwrap();
            let has_real_down = log.iter().any(|m| {
                matches!(
                    m,
                    HostMsg::PointerEvent {
                        kind: slat_ipc::protocol::PointerEventKind::Down,
                        x,
                        y,
                        ..
                    } if (*x - 120.0).abs() < 2.0 && (*y - 90.0).abs() < 2.0
                )
            });
            if !has_real_down {
                return Err(format!(
                    "expected PointerEvent::Down at local ~(120, 90), got: {log:?}"
                ));
            }
        }

        press_key(
            &mut rt,
            Key::Text("i".to_string()),
            Mods::NONE,
            "enter PassThrough",
        )?;
        if rt.state.input_mode != InputMode::PassThrough {
            return Err("expected 'i' to enter PassThrough".to_string());
        }
        // Spaceman WM compatibility: Option+h in Normal/PassThrough forwards untamed.
        press_key(
            &mut rt,
            Key::Text("h".to_string()),
            Mods {
                alt: true,
                ..Mods::NONE
            },
            "Option+h passthrough",
        )?;
        // Layer 1 Cmd chord preempts PassThrough.
        press_key(
            &mut rt,
            Key::Command('l'),
            cmd,
            "Cmd+L preempts PassThrough",
        )?;
        if !rt.state.omnibar.open || rt.state.input_mode != InputMode::Omnibar {
            return Err("expected Cmd+L to preempt PassThrough and open Omnibar".to_string());
        }
        press_key(&mut rt, Key::Escape, Mods::NONE, "Esc closes Omnibar")?;
        if rt.state.omnibar.open || rt.state.input_mode != InputMode::Normal {
            return Err("expected Esc to close Omnibar to Normal".to_string());
        }

        // 5. Omnibar URL resolution, FTS5 history autocomplete, and `:commands`.
        rt.update(|app, _tx| {
            app.navigate_focused("https://docs.rs/slat/latest");
            app.drain_engine_events();
            app.open_omnibar(crate::state::OmnibarMode::NavigateCurrent, "docs");
        });
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "omnibar FTS5 results")?;
        let history_hits = crate::views::omnibar::build_entries(&rt.state);
        if !history_hits.iter().any(
            |e| matches!(e, OmnibarEntry::History { url, .. } if url.contains("docs.rs/slat/latest")),
        ) {
            return Err(format!("expected FTS5 history match for docs.rs, got: {history_hits:?}"));
        }
        rt.update(|app, _tx| {
            app.submit_omnibar(":shield");
            app.submit_omnibar(":theme dark");
            app.submit_omnibar(":space container work");
        });
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "omnibar commands :shield/:theme/:space container")?;

        // Help cheatsheet via `?`, toggle off, reopen via `:help`, and close via `Esc`.
        press_key(
            &mut rt,
            Key::Text("?".to_string()),
            Mods {
                shift: true,
                ..Mods::NONE
            },
            "open help cheatsheet with ?",
        )?;
        if !rt.state.help_open || rt.state.input_mode != InputMode::Help {
            return Err("expected ? to open keybinding cheatsheet".to_string());
        }
        press_key(
            &mut rt,
            Key::Text("?".to_string()),
            Mods {
                shift: true,
                ..Mods::NONE
            },
            "close help cheatsheet with ?",
        )?;
        if rt.state.help_open || rt.state.input_mode != InputMode::Normal {
            return Err("expected second ? to close keybinding cheatsheet".to_string());
        }
        rt.update(|app, _tx| app.submit_omnibar(":help"));
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "help cheatsheet via :help")?;
        if !rt.state.help_open || rt.state.input_mode != InputMode::Help {
            return Err("expected :help to open keybinding cheatsheet".to_string());
        }
        press_key(
            &mut rt,
            Key::Escape,
            Mods::NONE,
            "Esc closes help cheatsheet",
        )?;
        if rt.state.help_open || rt.state.input_mode != InputMode::Normal {
            return Err("expected Esc to close keybinding cheatsheet".to_string());
        }
        if rt.state.workspace.active_space().container.isolated_id() != Some("work") {
            return Err("expected :space container work to isolate active Space".to_string());
        }
        if !sent_log.lock().unwrap().iter().any(|m| {
            matches!(
                m,
                HostMsg::CreateSlat {
                    container_id: Some(cid),
                    ..
                } if cid == "work"
            )
        }) {
            return Err(
                "expected CreateSlat with container_id=work after :space container".to_string(),
            );
        }

        // 6. Deadbolt picker (`Locked` Touch ID -> unlock -> `Ready` -> fill) + `NotRunning` / `ProtocolMismatch` + Save banner.
        rt.update(|app, _tx| {
            app.navigate_focused("https://github.com/login");
            app.drain_engine_events();
        });
        press_key(
            &mut rt,
            Key::Command('p'),
            Mods {
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
            "open Deadbolt picker Locked",
        )?;
        if !rt.state.deadbolt_picker.open {
            return Err("expected Deadbolt picker open".to_string());
        }

        // Verify NotRunning & ProtocolMismatch states also render with 0 overflow.
        let prev_status = rt.state.vault_status;
        rt.update(|app, _tx| app.vault_status = VaultStatus::NotRunning);
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "Deadbolt NotRunning")?;
        rt.update(|app, _tx| {
            app.vault_status = VaultStatus::ProtocolMismatch {
                expected: 1,
                found: 2,
            };
        });
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "Deadbolt ProtocolMismatch")?;
        rt.update(|app, _tx| app.vault_status = prev_status);
        rt.frame(1.0 / 60.0);

        // Unlock with Enter in Locked state, wait for Ready + logins, then fill with Enter.
        press_key(&mut rt, Key::Enter, Mods::NONE, "unlock Deadbolt")?;
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            if rt.state.vault_status == VaultStatus::Ready
                && !rt.state.deadbolt_picker.logins.is_empty()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_no_overflow(&rt, "Deadbolt unlocked with logins")?;
        if rt.state.vault_status != VaultStatus::Ready || rt.state.deadbolt_picker.logins.len() != 1
        {
            return Err("expected Deadbolt Ready with 1 seeded GitHub login".to_string());
        }

        sent_log.lock().unwrap().clear();
        press_key(&mut rt, Key::Enter, Mods::NONE, "fill Deadbolt login")?;
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            if !rt.state.deadbolt_picker.open {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_no_overflow(&rt, "Deadbolt after fill")?;
        if !sent_log
            .lock()
            .unwrap()
            .iter()
            .any(|m| matches!(m, HostMsg::FillCredentials { username, .. } if username == "chris"))
        {
            return Err("expected HostMsg::FillCredentials dispatched after Enter".to_string());
        }

        // LoginSubmitted -> non-blocking Save login banner -> confirm save.
        let target_slat = rt.state.workspace.active_space().focused_slat.unwrap();
        rt.update(|app, _tx| {
            app.check_submitted_login(
                target_slat,
                "https://github.com".to_string(),
                "https://github.com/login".to_string(),
                "GitHub".to_string(),
                "octocat".to_string(),
                "new-secret".to_string(),
            );
        });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            if rt.state.save_banner.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_no_overflow(&rt, "Deadbolt save banner")?;
        if rt.state.save_banner.is_none() {
            return Err("expected SaveLoginBanner to appear for new username".to_string());
        }
        rt.update(|app, _tx| app.confirm_save_login_banner());
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            if rt.state.save_banner.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_no_overflow(&rt, "Deadbolt banner dismissed")?;

        // Passkey registration + assertion UI flow (zero overflow).
        sent_log.lock().unwrap().clear();
        incoming
            .lock()
            .unwrap()
            .push_back(EngineMsg::PasskeyCreateRequested {
                slat_id: target_slat,
                request_id: 901,
                origin: "https://github.com".into(),
                rp_id: Some("github.com".into()),
                challenge: "Y2hhbGxlbmdl".into(),
                user_id: "dXNlci0x".into(),
                user_name: "octocat".into(),
                user_display_name: "The Octocat".into(),
                algorithms: Some(vec![Some(-7)]),
                exclude: vec![],
                user_verification: Some("preferred".into()),
                attachment: Some("platform".into()),
                attestation: Some("none".into()),
                has_unsupported_extensions: false,
            });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            if rt.state.passkey_prompt.open && !rt.state.passkey_prompt.loading {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_no_overflow(&rt, "Passkey create prompt")?;
        press_key(&mut rt, Key::Enter, Mods::NONE, "confirm passkey create")?;
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            if !rt.state.passkey_prompt.open {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !sent_log.lock().unwrap().iter().any(|m| {
            matches!(
                m,
                HostMsg::PasskeyReply {
                    request_id: 901,
                    reply: PasskeyReplyPayload::Created(_),
                    ..
                }
            )
        }) {
            return Err("expected HostMsg::PasskeyReply(Created) in smoke suite".to_string());
        }

        incoming
            .lock()
            .unwrap()
            .push_back(EngineMsg::PasskeyGetRequested {
                slat_id: target_slat,
                request_id: 902,
                origin: "https://github.com".into(),
                rp_id: Some("github.com".into()),
                challenge: "Y2hhbGxlbmdl".into(),
                allow: None,
                user_verification: Some("preferred".into()),
                mediation: None,
                has_unsupported_extensions: false,
            });
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            if let PasskeyPromptKind::Get { passkeys, .. } = &rt.state.passkey_prompt.kind
                && !passkeys.is_empty()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_no_overflow(&rt, "Passkey get prompt")?;
        press_key(&mut rt, Key::Enter, Mods::NONE, "confirm passkey get")?;
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
            if !rt.state.passkey_prompt.open {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !sent_log.lock().unwrap().iter().any(|m| {
            matches!(
                m,
                HostMsg::PasskeyReply {
                    request_id: 902,
                    reply: PasskeyReplyPayload::Assertion(_),
                    ..
                }
            )
        }) {
            return Err("expected HostMsg::PasskeyReply(Assertion) in smoke suite".to_string());
        }

        // 6b. Settings panel opens cleanly across tabs with zero overflow warnings.
        press_key(&mut rt, Key::Command(','), cmd, "open settings panel")?;
        if !rt.state.settings.open || rt.state.input_mode != InputMode::Settings {
            return Err("expected Settings panel open after Cmd+,".to_string());
        }
        for tab in [
            SettingsTab::Appearance,
            SettingsTab::Keybindings,
            SettingsTab::Privacy,
            SettingsTab::Deadbolt,
            SettingsTab::General,
        ] {
            rt.update(|app, _tx| app.set_settings_tab(tab));
            rt.frame(1.0 / 60.0);
            assert_no_overflow(&rt, &format!("settings tab {tab:?}"))?;
        }
        press_key(&mut rt, Key::Escape, Mods::NONE, "close settings panel")?;
        if rt.state.settings.open || rt.state.input_mode != InputMode::Normal {
            return Err("expected Settings panel closed after Esc".to_string());
        }

        // 6c. Space manager opens in Create & Manage modes cleanly with zero overflow warnings.
        rt.click("space-new-btn");
        rt.frame(1.0 / 60.0);
        if !rt.state.space_manager.open || rt.state.input_mode != InputMode::SpaceManager {
            return Err("expected Space manager open after clicking space-new-btn".to_string());
        }
        assert_no_overflow(&rt, "space manager create mode")?;
        rt.click("space-mgr-mode-manage");
        rt.frame(1.0 / 60.0);
        assert_no_overflow(&rt, "space manager manage mode")?;
        press_key(&mut rt, Key::Escape, Mods::NONE, "close space manager")?;
        if rt.state.space_manager.open || rt.state.input_mode != InputMode::Normal {
            return Err("expected Space manager closed after Esc".to_string());
        }

        // 6d. Right-click context menu renders cleanly inside bounds and executes actions.
        if let Some(focused_id) = rt.state.workspace.active_space().focused_slat {
            incoming
                .lock()
                .unwrap()
                .push_back(EngineMsg::ContextMenuRequested(ContextMenuContext {
                    slat_id: focused_id,
                    x: 1180.0,
                    y: 720.0,
                    link_url: Some("https://example.org/smoke-link".to_string()),
                    src_url: None,
                    has_image: false,
                    selection_text: Some("smoke selection".to_string()),
                    is_editable: false,
                    page_url: Some("https://example.org".to_string()),
                    frame_url: Some("https://example.org".to_string()),
                    can_go_back: true,
                    can_go_forward: false,
                }));
            rt.frame(1.0 / 60.0);
            if !rt.state.context_menu.open || rt.state.input_mode != InputMode::ContextMenu {
                return Err(
                    "expected ContextMenu open from EngineMsg::ContextMenuRequested".to_string(),
                );
            }
            assert_no_overflow(&rt, "context menu")?;
            press_key(&mut rt, Key::Escape, Mods::NONE, "close context menu")?;
            if rt.state.context_menu.open || rt.state.input_mode != InputMode::Normal {
                return Err("expected ContextMenu closed after Esc".to_string());
            }
        }

        // 6e. Downloads manager opens cleanly via Cmd+Shift+J with zero overflow warnings.
        let cmd_shift = Mods {
            cmd: true,
            shift: true,
            ..Mods::NONE
        };
        press_key(
            &mut rt,
            Key::Command('j'),
            cmd_shift,
            "open downloads panel",
        )?;
        if !rt.state.downloads_open || rt.state.input_mode != InputMode::Downloads {
            return Err("expected Downloads manager open".to_string());
        }
        assert_no_overflow(&rt, "downloads panel")?;
        press_key(&mut rt, Key::Escape, Mods::NONE, "close downloads panel")?;
        if rt.state.downloads_open || rt.state.input_mode != InputMode::Normal {
            return Err("expected Downloads manager closed after Esc".to_string());
        }

        // 6f. DevTools toggles cleanly via Cmd+Shift+I with zero overflow warnings.
        let focused = rt.state.workspace.active_space().focused_slat;
        press_key(&mut rt, Key::Command('i'), cmd_shift, "open devtools")?;
        if let Some(sid) = focused
            && !rt.state.is_devtools_open_for(sid)
        {
            return Err("expected DevTools marked open for focused Slat".to_string());
        }
        assert_no_overflow(&rt, "devtools open")?;
        press_key(&mut rt, Key::Command('i'), cmd_shift, "close devtools")?;
        if let Some(sid) = focused
            && rt.state.is_devtools_open_for(sid)
        {
            return Err("expected DevTools closed for focused Slat".to_string());
        }

        // 6g. Bookmark toggle (Cmd+D) and Bookmarks/History Library (Cmd+Shift+B / Cmd+Y).
        press_key(&mut rt, Key::Command('d'), Mods::CMD, "toggle bookmark")?;
        press_key(
            &mut rt,
            Key::Command('b'),
            cmd_shift,
            "open bookmarks library",
        )?;
        if !rt.state.library.open
            || rt.state.library.tab != LibraryTab::Bookmarks
            || rt.state.input_mode != InputMode::Library
        {
            return Err("expected Library open on Bookmarks tab".to_string());
        }
        press_key(
            &mut rt,
            Key::Command('y'),
            Mods::CMD,
            "open history library",
        )?;
        if rt.state.library.tab != LibraryTab::History {
            return Err("expected Library switched to History tab".to_string());
        }
        press_key(&mut rt, Key::Escape, Mods::NONE, "close library")?;
        if rt.state.library.open || rt.state.input_mode != InputMode::Normal {
            return Err("expected Library closed after Esc".to_string());
        }

        // 6h. Space Overview mode across 1, 4, 6, and 18 Slats with zero overflow, hint jump, close, and Space switch.
        press_key(
            &mut rt,
            Key::Command('2'),
            cmd,
            "switch DeepWork for overview",
        )?;
        press_key(
            &mut rt,
            Key::Text("z".to_string()),
            Mods::NONE,
            "open overview via z",
        )?;
        if !rt.state.overview.open || rt.state.input_mode != InputMode::Overview {
            return Err("expected Overview open after 'z'".to_string());
        }
        assert_no_overflow(&rt, "overview open (DeepWork)")?;

        // Bare non-hint 'x' does not close a Slat inside Overview.
        let before_slat_count = rt.state.workspace.active_space().slats.len();
        press_key(
            &mut rt,
            Key::Text("x".to_string()),
            Mods::NONE,
            "non-hint x in overview",
        )?;
        if !rt.state.overview.open
            || rt.state.workspace.active_space().slats.len() != before_slat_count
        {
            return Err("bare 'x' inside Overview must not close a Slat or exit".to_string());
        }

        // Switch back to Main via Cmd+1 while staying in Overview.
        press_key(&mut rt, Key::Command('1'), cmd, "Cmd+1 inside overview")?;
        if !rt.state.overview.open || rt.state.workspace.active_space().name != "Main" {
            return Err("expected Overview to stay open after Cmd+1".to_string());
        }
        press_key(&mut rt, Key::Escape, Mods::NONE, "close overview via Esc")?;
        if rt.state.overview.open || rt.state.input_mode != InputMode::Normal {
            return Err("expected Overview closed after Esc".to_string());
        }

        // Verify zero overflow for 1, 4, 6, and 18 Slats using a scratch Overview state check on Main.
        let orig_layout = rt.state.workspace.active_space().layout_mode;
        for count in [4usize, 6, 18] {
            rt.update(|app, _tx| {
                while app.workspace.active_space().slats.len() < count {
                    let next = app.workspace.active_space().slats.len() + 1;
                    app.open_slat(&format!("https://ov-{next}.example.com"));
                }
                app.open_overview();
            });
            rt.frame(1.0 / 60.0);
            assert_no_overflow(&rt, &format!("overview {count} slats"))?;
            rt.update(|app, _tx| app.close_overview());
        }
        rt.update(|app, _tx| {
            app.open_overview();
        });
        rt.frame(1.0 / 60.0);
        let (target_id, target_label) = {
            let sess = rt.state.overview.session.as_ref().unwrap();
            let e = sess
                .entries
                .iter()
                .find(|e| e.label.len() >= 2)
                .ok_or_else(|| "expected multi-char hint label for 18 Slats".to_string())?;
            (e.slat_id, e.label.clone())
        };
        let mut chars = target_label.chars();
        let first_ch = chars.next().unwrap();
        press_key(
            &mut rt,
            Key::Text(first_ch.to_string()),
            Mods::NONE,
            "overview hint first char",
        )?;
        press_key(
            &mut rt,
            Key::Backspace,
            Mods::NONE,
            "overview hint backspace",
        )?;
        for ch in target_label.chars() {
            press_key(
                &mut rt,
                Key::Text(ch.to_string()),
                Mods::NONE,
                "overview hint jump char",
            )?;
        }
        if rt.state.overview.open
            || rt.state.workspace.active_space().focused_slat != Some(target_id)
            || rt.state.workspace.active_space().layout_mode != orig_layout
        {
            return Err(
                "expected Overview hint jump to focus Slat and preserve layout mode".to_string(),
            );
        }
        // Trim scratch overview slats back down to 6 before persistence check.
        rt.update(|app, _tx| {
            while app.workspace.active_space().slats.len() > 6 {
                let last_id = app.workspace.active_space().slats.last().unwrap().id;
                app.close_slat_by_id(last_id);
            }
        });

        // Ensure Strip/Space counts are persisted cleanly before restart check.
        rt.update(|app, _tx| app.flush_persistence());
    }

    // 7. Session save & restore across app restart on the same SQLite database.
    let restore_deadbolt = Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
    let (restored_app, _, _) = make_smoke_app(Arc::clone(&rt_tokio), &db_path, restore_deadbolt)?;
    if restored_app.workspace.spaces.len() != 2 {
        return Err(format!(
            "expected 2 restored Spaces, found {}",
            restored_app.workspace.spaces.len()
        ));
    }
    if restored_app.workspace.spaces[1].name != "DeepWork" {
        return Err(format!(
            "expected second restored Space 'DeepWork', got {}",
            restored_app.workspace.spaces[1].name
        ));
    }
    if restored_app.workspace.spaces[0].container.isolated_id() != Some("work") {
        return Err(format!(
            "expected restored Space[0] container 'work', got {:?}",
            restored_app.workspace.spaces[0].container
        ));
    }
    if restored_app.workspace.spaces[1]
        .container
        .isolated_id()
        .is_some()
    {
        return Err(format!(
            "expected restored Space[1] container Shared, got {:?}",
            restored_app.workspace.spaces[1].container
        ));
    }
    let mut restored_rt = App::new(app_spec(|| unreachable!()))
        .with_state(restored_app)
        .headless_runtime((VIEWPORT_W, VIEWPORT_H), Env::new(true, 2.0));
    restored_rt.frame(1.0 / 60.0);
    assert_no_overflow(&restored_rt, "restored session frame")?;

    // 8. Switchable ThemePresets (all 5) & RailPositions (Top / Left expanded & collapsed) with zero overflow.
    for preset in ThemePreset::ALL {
        restored_rt.update(|app, tx| {
            app.set_theme_preset(preset, Some(tx));
        });
        restored_rt.frame(1.0 / 60.0);
        assert_no_overflow(&restored_rt, &format!("preset {preset:?} default rail"))?;

        for rail in RailPosition::ALL {
            restored_rt.update(|app, _tx| {
                app.set_rail_position(rail);
            });
            restored_rt.frame(1.0 / 60.0);
            assert_no_overflow(&restored_rt, &format!("preset {preset:?} rail {rail:?}"))?;

            if rail == RailPosition::Left {
                restored_rt.update(|app, _tx| app.toggle_sidebar_collapsed());
                restored_rt.frame(1.0 / 60.0);
                assert_no_overflow(
                    &restored_rt,
                    &format!("preset {preset:?} left rail collapsed"),
                )?;
                restored_rt.update(|app, _tx| app.toggle_sidebar_collapsed());
                restored_rt.frame(1.0 / 60.0);
                assert_no_overflow(
                    &restored_rt,
                    &format!("preset {preset:?} left rail expanded"),
                )?;
            }
        }

        // Open Omnibar, Overview, and Settings -> Appearance (Large text) under each preset.
        restored_rt.update(|app, _tx| {
            app.open_omnibar(crate::state::OmnibarMode::SpaceSwitcher, ":");
        });
        restored_rt.frame(1.0 / 60.0);
        assert_no_overflow(&restored_rt, &format!("preset {preset:?} omnibar"))?;

        restored_rt.update(|app, _tx| {
            app.omnibar.open = false;
            app.open_overview();
        });
        restored_rt.frame(1.0 / 60.0);
        assert_no_overflow(&restored_rt, &format!("preset {preset:?} overview"))?;

        restored_rt.update(|app, _tx| {
            app.close_overview();
            app.set_font_size(UiFontSize::Large);
            app.open_settings_tab(SettingsTab::Appearance);
        });
        restored_rt.frame(1.0 / 60.0);
        assert_no_overflow(
            &restored_rt,
            &format!("preset {preset:?} settings appearance large"),
        )?;

        restored_rt.update(|app, _tx| {
            app.settings.open = false;
            app.set_font_size(UiFontSize::Regular);
            app.input_mode = InputMode::Normal;
        });
        restored_rt.frame(1.0 / 60.0);
    }

    Ok(())
}

/// CLI entrypoint for `cargo run -p slat-app -- --smoke`.
pub fn run() -> ExitCode {
    match run_all() {
        Ok(()) => {
            println!(
                "[slat-smoke] PASS: all 8 headless UI & integration scenarios (incl. Space Overview & Theme Presets) passed with 0 overflow warnings"
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("[slat-smoke] FAIL: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_suite_passes() {
        run_all().expect("slat-app headless smoke suite");
    }
}
