use crate::BenchEntry;
use rune::{App, Env, Key, KeyEvent, Mods};
use serde_json::json;
use slat_app::views::settings_panel::SettingsTab;
use slat_app::{MockEngineHost, SlatApp, app_spec};
use slat_core::{Config, HintSession, HintTarget, InputMode, Store};
use slat_deadbolt::{DeadboltBackend, MockDeadboltBackend, VaultStatus};
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

const VIEWPORT_W: f32 = 1280.0;
const VIEWPORT_H: f32 = 800.0;

fn make_headless_app(
    rt_tokio: Arc<tokio::runtime::Runtime>,
    slat_count: usize,
) -> Result<SlatApp, String> {
    let store = Store::open_in_memory().map_err(|e| format!("Store::open_in_memory: {e}"))?;
    for i in 0..200usize {
        store
            .record_visit(
                &format!("https://docs-{}.example.com/guide/{i}", i % 10),
                &format!("Guide #{i} — Rust & Blood Systems Design"),
                1_760_000_000 + (i as i64) * 60,
            )
            .map_err(|e| format!("seed history: {e}"))?;
    }
    let engine = MockEngineHost::new();
    let deadbolt: Arc<dyn DeadboltBackend> = Arc::new(MockDeadboltBackend::new(VaultStatus::Ready));
    let mut app = SlatApp::with_backends(
        rt_tokio,
        Config::default(),
        store,
        Box::new(engine),
        deadbolt,
    );
    for i in 2..=slat_count {
        app.open_slat(&format!("https://tab-{i}.example.com/page/{i}"));
    }
    Ok(app)
}

pub fn run() -> Result<Vec<BenchEntry>, String> {
    let rt_tokio = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| format!("tokio rt: {e}"))?,
    );
    let mut out = Vec::new();

    // 1. Cold initial frame build time (15 fresh headless runtimes)
    let mut cold_samples = Vec::with_capacity(15);
    for _ in 0..15 {
        let app = make_headless_app(Arc::clone(&rt_tokio), 5)?;
        let t0 = Instant::now();
        let mut rt = App::new(app_spec(|| unreachable!()))
            .with_state(app)
            .headless_runtime((VIEWPORT_W, VIEWPORT_H), Env::new(true, 2.0));
        rt.frame(1.0 / 60.0);
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
        black_box(rt.overflow_warnings().len());
        cold_samples.push(elapsed_us);
    }
    out.push(BenchEntry::from_samples(
        "ui/cold_initial_frame",
        "us",
        1,
        cold_samples,
        None,
    ));

    // Shared runtime for warm steady-state and interactive transitions
    let app = make_headless_app(Arc::clone(&rt_tokio), 6)?;
    let mut rt = App::new(app_spec(|| unreachable!()))
        .with_state(app)
        .headless_runtime((VIEWPORT_W, VIEWPORT_H), Env::new(true, 2.0));
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }

    // 2a. Warm steady-state full frame rebuild (200 frames, invalidated via state touch every frame)
    let mut warm_samples = Vec::with_capacity(200);
    for _ in 0..200 {
        rt.update(|_app, _tx| {});
        let t0 = Instant::now();
        rt.frame(1.0 / 60.0);
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
        black_box(rt.overflow_warnings().len());
        warm_samples.push(elapsed_us);
    }
    out.push(BenchEntry::from_samples(
        "ui/warm_frame_rebuild",
        "us",
        1,
        warm_samples,
        Some(json!({
            "allocs_per_frame": null,
            "note": "crates/slat-bench enforces #![forbid(unsafe_code)] so no GlobalAlloc counter is installed"
        })),
    ));

    // 2b. Warm idle frame step (no state change / no invalidation, batched 1,000x/sample)
    const IDLE_BATCH: usize = 1_000;
    rt.frame(1.0 / 60.0);
    let mut idle_samples = Vec::with_capacity(50);
    for _ in 0..50 {
        let t0 = Instant::now();
        for _ in 0..IDLE_BATCH {
            rt.frame(1.0 / 60.0);
        }
        let elapsed_us = t0.elapsed().as_nanos() as f64 / (1_000.0 * (IDLE_BATCH as f64));
        black_box(rt.overflow_warnings().len());
        idle_samples.push(elapsed_us);
    }
    out.push(BenchEntry::from_samples(
        "ui/warm_frame_idle",
        "us",
        1,
        idle_samples,
        None,
    ));

    // 3. Interactive transition: Strip scroll (100 steps)
    let mut scroll_samples = Vec::with_capacity(100);
    for i in 0..100usize {
        let dx = if i % 2 == 0 { 120.0 } else { -80.0 };
        let t0 = Instant::now();
        rt.update(|app, _tx| {
            app.pan_strip_horizontal(dx);
        });
        rt.frame(1.0 / 60.0);
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
        black_box(rt.state.workspace.active_space().strip_scroll_x);
        scroll_samples.push(elapsed_us);
    }
    out.push(BenchEntry::from_samples(
        "ui/transition_strip_scroll",
        "us",
        1,
        scroll_samples,
        None,
    ));

    // 4. Interactive transition: Tile reflow toggle (100 toggles)
    let mut tile_samples = Vec::with_capacity(100);
    for _ in 0..100usize {
        let t0 = Instant::now();
        rt.key(KeyEvent {
            key: Key::Text("t".to_string()),
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
        black_box(rt.state.workspace.active_space().layout_mode);
        tile_samples.push(elapsed_us);
    }
    out.push(BenchEntry::from_samples(
        "ui/transition_tile_reflow",
        "us",
        1,
        tile_samples,
        None,
    ));

    // 5. Interactive transition: Hint filter typing (100 steps with 60 hint targets)
    let targets: Vec<HintTarget> = (0..60u64)
        .map(|i| HintTarget {
            id: i + 1,
            x: 40.0 + ((i % 6) as f32) * 180.0,
            y: 60.0 + ((i / 6) as f32) * 60.0,
            width: 140.0,
            height: 28.0,
            tag: "a".to_string(),
        })
        .collect();
    rt.update(|app, _tx| {
        app.hint_session = Some(HintSession::new(targets.clone(), false));
        app.input_mode = InputMode::Hint;
    });
    rt.frame(1.0 / 60.0);

    let first_ch = rt
        .state
        .hint_session
        .as_ref()
        .and_then(|h| h.entries.first())
        .and_then(|e| e.label.chars().next())
        .unwrap_or('s')
        .to_string();
    let mut hint_samples = Vec::with_capacity(100);
    for i in 0..100usize {
        let t0 = Instant::now();
        if i % 2 == 0 {
            rt.key(KeyEvent {
                key: Key::Text(first_ch.clone()),
                mods: Mods::NONE,
            });
        } else {
            rt.key(KeyEvent {
                key: Key::Backspace,
                mods: Mods::NONE,
            });
        }
        rt.frame(1.0 / 60.0);
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
        black_box(rt.state.hint_session.as_ref().map_or(0, |h| h.typed.len()));
        hint_samples.push(elapsed_us);
    }
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    out.push(BenchEntry::from_samples(
        "ui/transition_hint_filter",
        "us",
        1,
        hint_samples,
        None,
    ));

    // 6. Interactive transition: Omnibar typing + history hit refresh (100 steps)
    let cmd = Mods {
        cmd: true,
        ..Mods::NONE
    };
    rt.key(KeyEvent {
        key: Key::Command('l'),
        mods: cmd,
    });
    rt.frame(1.0 / 60.0);

    let omni_queries = [
        "r", "ru", "rus", "rust", "rust g", "rust gu", "b", "bl", "blo", "blood",
    ];
    let mut omni_samples = Vec::with_capacity(100);
    for i in 0..100usize {
        let q = omni_queries[i % omni_queries.len()];
        let t0 = Instant::now();
        rt.update(|app, _tx| {
            app.omnibar.query = rune::TextEdit::new(q);
            app.refresh_omnibar_hits();
        });
        rt.frame(1.0 / 60.0);
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
        black_box(rt.state.omnibar.history_hits.len());
        omni_samples.push(elapsed_us);
    }
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    out.push(BenchEntry::from_samples(
        "ui/transition_omnibar_typing",
        "us",
        1,
        omni_samples,
        None,
    ));

    // 7. Interactive transition: Settings panel tab switches (100 steps)
    rt.key(KeyEvent {
        key: Key::Command(','),
        mods: cmd,
    });
    rt.frame(1.0 / 60.0);
    let tabs = [
        SettingsTab::General,
        SettingsTab::Appearance,
        SettingsTab::Keybindings,
        SettingsTab::Privacy,
        SettingsTab::Deadbolt,
    ];
    let mut settings_samples = Vec::with_capacity(100);
    for i in 0..100usize {
        let tab = tabs[i % tabs.len()];
        let t0 = Instant::now();
        rt.update(|app, _tx| {
            app.set_settings_tab(tab);
        });
        rt.frame(1.0 / 60.0);
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
        black_box(rt.state.settings.tab);
        settings_samples.push(elapsed_us);
    }
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    out.push(BenchEntry::from_samples(
        "ui/transition_settings_tabs",
        "us",
        1,
        settings_samples,
        None,
    ));

    Ok(out)
}
