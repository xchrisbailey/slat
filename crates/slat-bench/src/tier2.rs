use crate::BenchEntry;
use deadbolt_proto::daemon::{
    Command as DeadboltCommand, Message as DeadboltMessage, PROTOCOL_VERSION as DEADBOLT_PROTO_V,
    Reply as DeadboltReply, Request as DeadboltRequest,
};
use rune::NativeSurface;
use serde_json::json;
use slat_core::{
    Config, InputMode, KeyRouter, KeyStroke, KeymapOverrides, Modifiers, SlatId, SlatState,
    SpaceId, SpaceState, Store, WidthPreset, compute_overview_layout, compute_strip_layout,
    compute_tile_layout, generate_hint_labels,
};
use slat_deadbolt::normalize_eligible_origin;
use slat_ipc::{
    CursorKind, EngineMsg, HostMsg, IpcListener, KeyEventKind, MachSurfacePipe, MachSurfaceSender,
    MouseButton, OwnedIoSurface, PointerEventKind, ScrollEdge, connect,
};
use slat_privacy::{
    AdBlocker, ResourceType, compile_snapshot, hardened_referrer, strip_tracking_params,
};
use std::hint::black_box;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

const VIEWPORT_W: f32 = 1440.0;
const VIEWPORT_H: f32 = 900.0;
const GAP: f32 = 8.0;

fn make_space(count: usize) -> SpaceState {
    let mut space = SpaceState::new(SpaceId(1), "Bench");
    let presets = [
        WidthPreset::Half,
        WidthPreset::ThreeQuarter,
        WidthPreset::Full,
    ];
    for i in 0..count {
        let id = SlatId((i + 1) as u64);
        let mut slat = SlatState::new(id, format!("https://site-{i}.example.com/page/{i}"));
        slat.width_preset = presets[i % presets.len()];
        slat.title = format!("Bench Page {i}");
        space.slats.push(slat);
    }
    if count > 0 {
        space.focused_slat = Some(SlatId(((count / 2) + 1) as u64));
        space.strip_scroll_x = 1200.0;
    }
    space
}

fn measure_us<F: FnMut() -> u64>(warmup: usize, iters: usize, mut f: F) -> Vec<f64> {
    for _ in 0..warmup {
        let _ = black_box(f());
    }
    let mut samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        let acc = f();
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
        black_box(acc);
        samples.push(elapsed_us);
    }
    samples
}

fn measure_ms<F: FnMut() -> u64>(warmup: usize, iters: usize, mut f: F) -> Vec<f64> {
    for _ in 0..warmup {
        let _ = black_box(f());
    }
    let mut samples = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        let acc = f();
        let elapsed_ms = t0.elapsed().as_nanos() as f64 / 1_000_000.0;
        black_box(acc);
        samples.push(elapsed_ms);
    }
    samples
}

pub fn run(corpus_path: &Path) -> Result<Vec<BenchEntry>, String> {
    let mut out = Vec::new();
    bench_core(&mut out)?;
    bench_privacy(corpus_path, &mut out)?;
    bench_ipc(&mut out)?;
    bench_deadbolt(&mut out)?;
    Ok(out)
}

fn bench_core(out: &mut Vec<BenchEntry>) -> Result<(), String> {
    // Strip, Tile, and Overview layout for 10 / 50 / 200 Slats
    // Batch 1,000 calls per timed sample to eliminate arm64 41.67ns timer-tick quantization.
    const LAYOUT_BATCH: usize = 1_000;
    for &count in &[10usize, 50, 200] {
        let space = make_space(count);
        let strip_samples: Vec<f64> = measure_us(5, 100, || {
            let mut acc = 0u64;
            for _ in 0..LAYOUT_BATCH {
                let layout = compute_strip_layout(black_box(&space), VIEWPORT_W, VIEWPORT_H, GAP);
                acc = acc.wrapping_add(
                    layout.rects.len() as u64 + layout.content_width.to_bits() as u64,
                );
            }
            acc
        })
        .into_iter()
        .map(|us| us / (LAYOUT_BATCH as f64))
        .collect();
        out.push(BenchEntry::from_samples(
            format!("core/strip_layout_{count}"),
            "us",
            1,
            strip_samples,
            None,
        ));

        let tile_samples: Vec<f64> = measure_us(5, 100, || {
            let mut acc = 0u64;
            for _ in 0..LAYOUT_BATCH {
                let layout = compute_tile_layout(black_box(&space), VIEWPORT_W, VIEWPORT_H, GAP);
                acc = acc
                    .wrapping_add(layout.rects.len() as u64 + layout.pagination.end_index as u64);
            }
            acc
        })
        .into_iter()
        .map(|us| us / (LAYOUT_BATCH as f64))
        .collect();
        out.push(BenchEntry::from_samples(
            format!("core/tile_layout_{count}"),
            "us",
            1,
            tile_samples,
            None,
        ));

        let ov_samples: Vec<f64> = measure_us(5, 100, || {
            let mut acc = 0u64;
            for _ in 0..LAYOUT_BATCH {
                let layout =
                    compute_overview_layout(black_box(&space), VIEWPORT_W, VIEWPORT_H, GAP);
                acc = acc.wrapping_add(layout.cards.len() as u64 + layout.cols as u64);
            }
            acc
        })
        .into_iter()
        .map(|us| us / (LAYOUT_BATCH as f64))
        .collect();
        out.push(BenchEntry::from_samples(
            format!("core/overview_layout_{count}"),
            "us",
            1,
            ov_samples,
            None,
        ));
    }

    // Prefix-free Hint label generation for 100 / 1,000 / 10,000 targets
    for &(count, iters) in &[(100usize, 200usize), (1_000, 100), (10_000, 25)] {
        let samples = measure_us(10, iters, || {
            let labels = generate_hint_labels(black_box(count));
            labels.len() as u64 + labels.last().map_or(0, |s| s.len() as u64)
        });
        out.push(BenchEntry::from_samples(
            format!("core/hints_{count}"),
            "us",
            count as u64,
            samples,
            None,
        ));
    }

    // KeyRouter dispatch (100,000 keystrokes per sample)
    let strokes = [
        (InputMode::Normal, KeyStroke::bare("j")),
        (InputMode::Normal, KeyStroke::bare("k")),
        (InputMode::Normal, KeyStroke::bare("f")),
        (InputMode::Normal, KeyStroke::bare("g")),
        (InputMode::Normal, KeyStroke::bare("g")),
        (InputMode::Normal, KeyStroke::bare("r")),
        (InputMode::Normal, KeyStroke::cmd("l")),
        (InputMode::Normal, KeyStroke::cmd("1")),
        (
            InputMode::Normal,
            KeyStroke {
                key: "a".to_string(),
                modifiers: Modifiers {
                    opt: true,
                    ..Modifiers::default()
                },
            },
        ),
        (InputMode::WebInput, KeyStroke::bare("a")),
        (InputMode::WebInput, KeyStroke::cmd("t")),
        (InputMode::PassThrough, KeyStroke::bare("x")),
        (InputMode::PassThrough, KeyStroke::bare("Escape")),
        (InputMode::Normal, KeyStroke::cmd_shift("t")),
        (InputMode::Normal, KeyStroke::bare("[")),
        (InputMode::Normal, KeyStroke::bare("]")),
    ];
    let mut router = KeyRouter::new(KeymapOverrides::default());
    let kr_samples = measure_ms(3, 15, || {
        let mut dispatched = 0u64;
        for i in 0..100_000usize {
            let (mode, ref stroke) = strokes[i & 15];
            let outcome = router.route(mode, false, stroke);
            dispatched = dispatched.wrapping_add(u64::from(!matches!(
                outcome,
                slat_core::RouteOutcome::ForwardToPage
            )));
        }
        dispatched
    });
    out.push(BenchEntry::from_samples(
        "core/keyrouter_100k",
        "ms",
        100_000,
        kr_samples,
        None,
    ));

    // TOML config parse & serialize roundtrip
    let sample_toml = r#"
theme = "dark"
theme_preset = "spatial_aurora"
ui_font = "geist"
ui_font_size = "regular"
rail_position = "left"
sidebar_collapsed = false
corner_radius = "soft"
window_padding = "subtle"
slat_gap = "default"
accent_color = "indigo"
search_engine = "https://kagi.com/search?q={}"
homepage = "https://slat.dev"
https_first = true
adblock_enabled = true
scroll_step_px = 140.0

[keybindings]
open_omnibar = "Cmd+k"
toggle_layout = "T"
cycle_width = "R"
"#;
    let cfg_samples = measure_us(20, 200, || {
        let parsed: Config = toml::from_str(black_box(sample_toml)).expect("valid config toml");
        let serialized = toml::to_string_pretty(&parsed).expect("serialize config toml");
        serialized.len() as u64
    });
    out.push(BenchEntry::from_samples(
        "core/config_toml_roundtrip",
        "us",
        1,
        cfg_samples,
        None,
    ));

    // SQLite WAL + FTS5 10,000-row history ingest + FTS5 frecency search
    let topics = [
        "rust",
        "blood",
        "chromium",
        "macos",
        "metal",
        "sqlite",
        "adblock",
        "deadbolt",
        "performance",
        "spatial",
    ];
    let mut ingest_samples = Vec::with_capacity(5);
    let tmp = TempDir::new().map_err(|e| format!("TempDir: {e}"))?;
    let mut last_db_path = tmp.path().join("hist_0.db");
    for run_idx in 0..5usize {
        let db_path = tmp.path().join(format!("hist_{run_idx}.db"));
        let store = Store::open(&db_path).map_err(|e| format!("Store::open: {e}"))?;
        let t0 = Instant::now();
        for i in 0..10_000usize {
            let topic = topics[i % topics.len()];
            let url = format!("https://{topic}-{}.example.com/docs/article/{i}", i % 50);
            let title = format!("{topic} Engineering Guide #{i} — Slat Benchmark");
            let epoch = 1_760_000_000i64 + (i as i64) * 30;
            store
                .record_visit(&url, &title, epoch)
                .map_err(|e| format!("record_visit: {e}"))?;
        }
        let elapsed_ms = t0.elapsed().as_nanos() as f64 / 1_000_000.0;
        ingest_samples.push(elapsed_ms);
        last_db_path = db_path;
    }
    out.push(BenchEntry::from_samples(
        "core/sqlite_history_ingest_10k",
        "ms",
        10_000,
        ingest_samples,
        None,
    ));

    // FTS5 frecency search over the 10,000-row DB (10 queries per sample)
    let search_store =
        Store::open(&last_db_path).map_err(|e| format!("Store::open search: {e}"))?;
    let queries = [
        "rust",
        "blood",
        "chromium",
        "metal",
        "sqlite",
        "adblock",
        "deadbolt",
        "performance",
        "spatial",
        "engineering",
    ];
    let now_epoch = 1_760_350_000i64;
    let search_samples = measure_us(10, 100, || {
        let mut total_hits = 0u64;
        for q in queries {
            let hits = search_store
                .search_history(q, now_epoch, 20)
                .expect("search_history");
            total_hits += hits.len() as u64;
        }
        total_hits
    });
    out.push(BenchEntry::from_samples(
        "core/sqlite_fts5_search",
        "us",
        queries.len() as u64,
        search_samples,
        None,
    ));

    Ok(())
}

fn bench_privacy(corpus_path: &Path, out: &mut Vec<BenchEntry>) -> Result<(), String> {
    let corpus_text = std::fs::read_to_string(corpus_path)
        .map_err(|e| format!("read corpus {}: {e}", corpus_path.display()))?;
    let rule_count = corpus_text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('!'))
        .count();

    // Compile time from filter list text
    let compile_samples = measure_ms(2, 10, || {
        let blocker = AdBlocker::from_filter_lists([corpus_text.as_str()]);
        u64::from(
            blocker
                .check_request(
                    "https://doubleclick.net/ads.js",
                    "https://news.example.com/",
                    ResourceType::Script,
                    true,
                )
                .is_blocked(),
        )
    });
    out.push(BenchEntry::from_samples(
        "privacy/filter_compile",
        "ms",
        rule_count as u64,
        compile_samples,
        Some(json!({ "active_rules": rule_count })),
    ));

    // Snapshot save (.dat) and load (.dat)
    let tmp = TempDir::new().map_err(|e| format!("TempDir privacy: {e}"))?;
    let corpus_dir = tmp.path().join("lists");
    std::fs::create_dir_all(&corpus_dir).map_err(|e| format!("mkdir lists: {e}"))?;
    std::fs::write(corpus_dir.join("easylist_bench.txt"), &corpus_text)
        .map_err(|e| format!("write corpus copy: {e}"))?;
    let snap_path = tmp.path().join("filters.dat");
    let snap_bytes_disk =
        compile_snapshot(&corpus_dir, &snap_path).map_err(|e| format!("compile_snapshot: {e}"))?;

    let blocker = AdBlocker::from_filter_lists([corpus_text.as_str()]);
    let mut snapshot_len = 0usize;
    let save_samples = measure_ms(3, 15, || {
        let bytes = blocker.serialize_snapshot();
        snapshot_len = bytes.len();
        bytes.len() as u64
    });
    out.push(BenchEntry::from_samples(
        "privacy/snapshot_save",
        "ms",
        1,
        save_samples,
        Some(json!({
            "snapshot_bytes": snapshot_len,
            "disk_snapshot_bytes": snap_bytes_disk,
            "format": ".dat"
        })),
    ));

    let snap_bytes = blocker.serialize_snapshot();
    let load_samples = measure_ms(3, 15, || {
        let loaded = AdBlocker::from_snapshot_bytes(&snap_bytes).expect("deserialize snapshot");
        u64::from(
            loaded
                .check_request(
                    "https://doubleclick.net/ads.js",
                    "https://news.example.com/",
                    ResourceType::Script,
                    true,
                )
                .is_blocked(),
        )
    });
    out.push(BenchEntry::from_samples(
        "privacy/snapshot_load",
        "ms",
        1,
        load_samples,
        Some(json!({ "snapshot_bytes": snap_bytes.len(), "format": ".dat" })),
    ));

    // 100,000-URL check_request workload (100 deterministic URLs x 1,000 repeats)
    let tlds = ["com", "net", "io", "org", "co", "xyz", "click"];
    let mut urls: Vec<(String, String, ResourceType)> = Vec::with_capacity(100);
    for i in 0..100usize {
        let entry = match i % 5 {
            // Domain-anchored third-party ad hits
            0 => {
                let idx = (i * 13) % 1400;
                let tld = tlds[idx % tlds.len()];
                (
                    format!("https://adnet-{idx:04}.example-ads.{tld}/bundle.js"),
                    "https://news.example.com/article/42".to_string(),
                    ResourceType::Script,
                )
            }
            // Clean first-party & CDN misses
            1 => (
                format!("https://cdn.example.com/assets/chunk-{i}.js"),
                "https://news.example.com/article/42".to_string(),
                ResourceType::Script,
            ),
            // Exception-matched (@@) allowlist URLs
            2 => {
                let idx = (i * 5) % 1200;
                let tld = tlds[idx % tlds.len()];
                (
                    format!("https://adnet-{idx:04}.example-ads.{tld}/sdk.js"),
                    "https://news.example.com/article/42".to_string(),
                    ResourceType::Script,
                )
            }
            // Path / wildcard / regex hits
            3 => {
                if i % 2 == 0 {
                    (
                        format!("https://ads{:03}a.regex-net.example/v2/slot.js", i % 120),
                        "https://blog.example.org/post".to_string(),
                        ResourceType::Script,
                    )
                } else {
                    (
                        format!("https://media.example.net/ad-slot-{:04}/banner.js", i * 4),
                        "https://blog.example.org/post".to_string(),
                        ResourceType::Script,
                    )
                }
            }
            // Clean images / XHR misses
            _ => (
                format!("https://images.example.org/photos/hero-{i}.webp"),
                "https://shop.example.net/item/99".to_string(),
                ResourceType::Image,
            ),
        };
        urls.push(entry);
    }

    let mut last_blocked = 0u64;
    let check_samples = measure_ms(2, 10, || {
        let mut blocked = 0u64;
        for _ in 0..1_000usize {
            for (u, src, rt) in &urls {
                if blocker.check_request(u, src, *rt, true).is_blocked() {
                    blocked += 1;
                }
            }
        }
        last_blocked = blocked;
        blocked
    });
    out.push(BenchEntry::from_samples(
        "privacy/check_request_100k",
        "ms",
        100_000,
        check_samples,
        Some(json!({ "blocked_of_100k": last_blocked })),
    ));

    // Cosmetic lookup throughput (10,000 lookups)
    let cosmetic_urls = [
        "https://news.example.com/story/1",
        "https://blog.example.org/post/2",
        "https://shop.example.net/product/3",
        "https://video.example.io/watch/4",
        "https://docs.example.dev/guide/5",
        "https://clean.example.com/home",
    ];
    let cosmetic_samples = measure_ms(2, 10, || {
        let mut total_sel = 0u64;
        for i in 0..10_000usize {
            let res = blocker.url_cosmetic_resources(cosmetic_urls[i % cosmetic_urls.len()]);
            total_sel += res.hide_selectors.len() as u64;
        }
        total_sel
    });
    out.push(BenchEntry::from_samples(
        "privacy/cosmetic_lookup_10k",
        "ms",
        10_000,
        cosmetic_samples,
        None,
    ));

    // Tracking-parameter strip throughput (100,000 calls)
    let tracking_urls = [
        "https://news.example.com/article?id=42&utm_source=newsletter&utm_medium=email&fbclid=IwAR123456&page=2",
        "https://shop.example.net/item/99?color=blue&gclid=Cj0KCQjw&mc_cid=abc&size=large",
        "https://docs.example.dev/api/reference?section=intro&version=2",
        "https://video.example.io/watch?v=dQw4w9WgXcQ&si=abcdef12345&t=42",
        "https://blog.example.org/posts/2026/rust-vs-blood",
    ];
    let strip_samples = measure_ms(2, 10, || {
        let mut stripped = 0u64;
        for i in 0..100_000usize {
            if let Some(s) = strip_tracking_params(tracking_urls[i % tracking_urls.len()]) {
                stripped += s.len() as u64;
            }
        }
        stripped
    });
    out.push(BenchEntry::from_samples(
        "privacy/tracking_strip_100k",
        "ms",
        100_000,
        strip_samples,
        None,
    ));

    // Hardened referrer throughput (100,000 calls)
    let ref_pairs = [
        (
            "https://news.example.com/article/42?secret=1",
            "https://news.example.com/assets/app.js",
        ),
        (
            "https://news.example.com/article/42?secret=1",
            "https://cdn.other-site.org/lib.js",
        ),
        (
            "https://secure.example.com/login",
            "http://insecure.example.net/pixel",
        ),
        (
            "http://localhost:8080/page",
            "http://localhost:8080/api/data",
        ),
        ("data:text/html,<h1>hi</h1>", "https://example.com/"),
    ];
    let ref_samples = measure_ms(2, 10, || {
        let mut bytes = 0u64;
        for i in 0..100_000usize {
            let (from, to) = ref_pairs[i % ref_pairs.len()];
            if let Some(r) = hardened_referrer(from, to) {
                bytes += r.len() as u64;
            }
        }
        bytes
    });
    out.push(BenchEntry::from_samples(
        "privacy/hardened_referrer_100k",
        "ms",
        100_000,
        ref_samples,
        None,
    ));

    Ok(())
}

fn bench_ipc(out: &mut Vec<BenchEntry>) -> Result<(), String> {
    let s1 = SlatId(42);
    let mods = Modifiers {
        cmd: true,
        shift: false,
        ctrl: false,
        opt: false,
    };
    let host_msgs = [
        HostMsg::CreateSlat {
            slat_id: s1,
            url: "https://github.com/xchrisbailey/slat".to_string(),
            width_pt: 1200.0,
            height_pt: 800.0,
            scale: 2.0,
            container_id: Some("work".to_string()),
        },
        HostMsg::SetVisibility {
            slat_id: s1,
            visible: true,
            width_pt: 960.0,
            height_pt: 780.0,
            scale: 2.0,
        },
        HostMsg::PointerEvent {
            slat_id: s1,
            kind: PointerEventKind::Move,
            x: 412.5,
            y: 318.25,
            button: Some(MouseButton::Left),
            click_count: 1,
            modifiers: mods,
        },
        HostMsg::WheelEvent {
            slat_id: s1,
            x: 500.0,
            y: 400.0,
            delta_x: 0.0,
            delta_y: -32.0,
            modifiers: Modifiers::default(),
        },
        HostMsg::KeyEvent {
            slat_id: s1,
            kind: KeyEventKind::KeyDown,
            key: "j".to_string(),
            text: Some("j".to_string()),
            key_code: 74,
            native_key_code: 38,
            modifiers: Modifiers::default(),
            is_repeat: false,
        },
        HostMsg::ScrollTo {
            slat_id: s1,
            edge: ScrollEdge::Top,
        },
        HostMsg::Navigate {
            slat_id: s1,
            url: "https://example.com/docs?q=bench".to_string(),
        },
        HostMsg::FocusSlat {
            slat_id: s1,
            focused: true,
        },
    ];
    let engine_msgs = [
        EngineMsg::Ready { version: 2 },
        EngineMsg::SlatMeta {
            slat_id: s1,
            url: "https://github.com/xchrisbailey/slat".to_string(),
            title: "xchrisbailey/slat: Keyboard-first macOS browser".to_string(),
            can_go_back: true,
            can_go_forward: false,
            is_loading: false,
        },
        EngineMsg::SlatCursor {
            slat_id: s1,
            cursor: CursorKind::Pointer,
        },
        EngineMsg::SlatBlockedCount {
            slat_id: s1,
            total_blocked: 24,
        },
        EngineMsg::FrameAck {
            slat_id: s1,
            frame_id: 1204,
        },
    ];

    // 100,000 NDJSON encodes (50k HostMsg + 50k EngineMsg)
    let enc_samples = measure_ms(2, 10, || {
        let mut total_bytes = 0u64;
        for i in 0..50_000usize {
            let line = host_msgs[i % host_msgs.len()]
                .to_ndjson_line()
                .expect("encode host");
            total_bytes += line.len() as u64;
        }
        for i in 0..50_000usize {
            let line = engine_msgs[i % engine_msgs.len()]
                .to_ndjson_line()
                .expect("encode engine");
            total_bytes += line.len() as u64;
        }
        total_bytes
    });
    out.push(BenchEntry::from_samples(
        "ipc/ndjson_encode_100k",
        "ms",
        100_000,
        enc_samples,
        None,
    ));

    // Pre-encoded lines for 100,000 NDJSON decodes
    let host_lines: Vec<String> = host_msgs
        .iter()
        .map(|m| m.to_ndjson_line().expect("encode host"))
        .collect();
    let engine_lines: Vec<String> = engine_msgs
        .iter()
        .map(|m| m.to_ndjson_line().expect("encode engine"))
        .collect();

    let dec_samples = measure_ms(2, 10, || {
        let mut acc = 0u64;
        for i in 0..50_000usize {
            let m =
                HostMsg::from_ndjson_line(&host_lines[i % host_lines.len()]).expect("decode host");
            acc += u64::from(!matches!(m, HostMsg::Shutdown));
        }
        for i in 0..50_000usize {
            let m = EngineMsg::from_ndjson_line(&engine_lines[i % engine_lines.len()])
                .expect("decode engine");
            acc += u64::from(!matches!(m, EngineMsg::Ready { version: 0 }));
        }
        acc
    });
    out.push(BenchEntry::from_samples(
        "ipc/ndjson_decode_100k",
        "ms",
        100_000,
        dec_samples,
        None,
    ));

    // Live AF_UNIX NDJSON ping-pong latency (500 measured round trips)
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("tokio rt: {e}"))?;

    let unix_samples = rt.block_on(async {
        let tmp = TempDir::new().map_err(|e| format!("TempDir unix: {e}"))?;
        let sock = tmp.path().join("ping.sock");
        let listener = IpcListener::bind(&sock).map_err(|e| format!("IpcListener::bind: {e}"))?;

        let server = tokio::spawn(async move {
            let (mut rx, mut tx) = listener
                .accept::<HostMsg, EngineMsg>()
                .await
                .expect("accept");
            while let Ok(Some(msg)) = rx.recv().await {
                match msg {
                    HostMsg::Shutdown => break,
                    HostMsg::FocusSlat { slat_id, .. } => {
                        tx.send(&EngineMsg::FrameAck {
                            slat_id,
                            frame_id: slat_id.0,
                        })
                        .await
                        .expect("server send");
                    }
                    _ => {}
                }
            }
        });

        let (mut rx, mut tx) = connect::<EngineMsg, HostMsg>(&sock)
            .await
            .map_err(|e| format!("connect: {e}"))?;

        // Warmup 50
        for i in 0..50u64 {
            tx.send(&HostMsg::FocusSlat {
                slat_id: SlatId(i + 1),
                focused: true,
            })
            .await
            .map_err(|e| format!("warmup send: {e}"))?;
            let _ = rx.recv().await.map_err(|e| format!("warmup recv: {e}"))?;
        }

        let mut samples = Vec::with_capacity(500);
        for i in 0..500u64 {
            let t0 = Instant::now();
            tx.send(&HostMsg::FocusSlat {
                slat_id: SlatId(i + 100),
                focused: true,
            })
            .await
            .map_err(|e| format!("send: {e}"))?;
            let reply = rx.recv().await.map_err(|e| format!("recv: {e}"))?;
            let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
            black_box(reply);
            samples.push(elapsed_us);
        }

        let _ = tx.send(&HostMsg::Shutdown).await;
        let _ = server.await;
        Ok::<Vec<f64>, String>(samples)
    })?;
    out.push(BenchEntry::from_samples(
        "ipc/unix_ping_pong",
        "us",
        1,
        unix_samples,
        None,
    ));

    // Live macOS Mach IOSurface frame pipe round-trip latency & max sustain FPS
    let pipe = MachSurfacePipe::new().map_err(|e| format!("MachSurfacePipe: {e}"))?;
    let sender = MachSurfaceSender::connect(pipe.service_name())
        .map_err(|e| format!("MachSurfaceSender::connect: {e}"))?;
    let slat = SlatId(77);
    let surface = NativeSurface::new();
    let wake_count = Arc::new(AtomicU64::new(0));
    let wake_flag = Arc::clone(&wake_count);
    surface.set_waker(Arc::new(move || {
        wake_flag.fetch_add(1, Ordering::Release);
    }));
    pipe.register_surface(slat, surface.clone());

    let iosurf =
        OwnedIoSurface::new_bgra(1280, 800).ok_or_else(|| "IOSurfaceCreate failed".to_string())?;

    // Warmup 30 frames
    for f in 1..=30u64 {
        let before = wake_count.load(Ordering::Acquire);
        sender
            .send_owned_iosurface(&iosurf, slat, f, 200)
            .map_err(|e| format!("mach warmup send: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(2);
        while wake_count.load(Ordering::Acquire) == before && Instant::now() < deadline {
            std::hint::spin_loop();
        }
    }

    // 500 measured round-trips (send -> receiver import -> waker fired)
    let mut mach_rtt_samples = Vec::with_capacity(500);
    for f in 100..600u64 {
        let before = wake_count.load(Ordering::Acquire);
        let t0 = Instant::now();
        sender
            .send_owned_iosurface(&iosurf, slat, f, 200)
            .map_err(|e| format!("mach rtt send: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(2);
        while wake_count.load(Ordering::Acquire) == before && Instant::now() < deadline {
            std::hint::spin_loop();
        }
        let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
        mach_rtt_samples.push(elapsed_us);
    }
    out.push(BenchEntry::from_samples(
        "ipc/mach_iosurface_rtt",
        "us",
        1,
        mach_rtt_samples,
        Some(json!({ "width": 1280, "height": 800 })),
    ));

    // Sustained burst throughput (5 bursts of 2,000 frames)
    let mut fps_samples = Vec::with_capacity(5);
    let mut frame_seq = 1_000u64;
    for _ in 0..5 {
        let burst = 2_000u64;
        let start_wakes = wake_count.load(Ordering::Acquire);
        let t0 = Instant::now();
        for _ in 0..burst {
            frame_seq += 1;
            sender
                .send_owned_iosurface(&iosurf, slat, frame_seq, 200)
                .map_err(|e| format!("mach burst send: {e}"))?;
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while wake_count.load(Ordering::Acquire) < start_wakes + burst && Instant::now() < deadline
        {
            std::hint::spin_loop();
        }
        let secs = t0.elapsed().as_secs_f64();
        let received = wake_count
            .load(Ordering::Acquire)
            .saturating_sub(start_wakes);
        let fps = if secs > 0.0 {
            (received as f64) / secs
        } else {
            0.0
        };
        fps_samples.push(fps);
    }
    out.push(BenchEntry::from_samples(
        "ipc/mach_iosurface_max_fps",
        "fps",
        2_000,
        fps_samples,
        Some(json!({ "higher_is_better": true, "frames_per_burst": 2000 })),
    ));

    pipe.shutdown();
    Ok(())
}

fn bench_deadbolt(out: &mut Vec<BenchEntry>) -> Result<(), String> {
    // Origin normalization throughput (100,000 calls)
    let origins = [
        "https://github.com/login",
        "https://SUB.Example.COM:8443/path?a=1",
        "http://localhost:3000/auth",
        "http://127.0.0.1:8080/signin",
        "http://app.test:5173/",
        "http://insecure.example.com/login",
        "file:///etc/passwd",
        "https://user:pass@github.com/",
        "null",
        "https://accounts.google.com/v3/signin",
    ];
    let norm_samples = measure_ms(2, 10, || {
        let mut ok_count = 0u64;
        for i in 0..100_000usize {
            if let Ok(norm) = normalize_eligible_origin(origins[i % origins.len()]) {
                ok_count += norm.len() as u64;
            }
        }
        ok_count
    });
    out.push(BenchEntry::from_samples(
        "deadbolt/origin_normalize_100k",
        "ms",
        100_000,
        norm_samples,
        None,
    ));

    // Local AF_UNIX mock v48 JSON daemon request/reply latency
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| format!("tokio deadbolt rt: {e}"))?;

    let daemon_samples = rt.block_on(async {
        let tmp = TempDir::new().map_err(|e| format!("TempDir deadbolt: {e}"))?;
        let sock_path = tmp.path().join("daemon.sock");
        let listener = UnixListener::bind(&sock_path).map_err(|e| format!("bind deadbolt: {e}"))?;

        let list_json = {
            let mut s = serde_json::to_string(&DeadboltMessage::Ok {
                reply: DeadboltReply::SiteLogins {
                    site: "github.com".into(),
                    logins: vec![],
                },
            })
            .expect("serialize logins");
            s.push('\n');
            s
        };

        let total_expected = 220usize; // 20 warmup + 200 measured
        let server = tokio::spawn(async move {
            for _ in 0..total_expected {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let list_line = list_json.clone();
                tokio::spawn(async move {
                    let (r, mut w) = stream.into_split();
                    let mut reader = BufReader::new(r);
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let _req: Result<DeadboltRequest, _> = serde_json::from_str(line.trim());
                    let _ = w.write_all(list_line.as_bytes()).await;
                });
            }
        });

        async fn rpc_list_logins(sock: &Path, raw_origin: &str) -> Result<usize, String> {
            let origin =
                normalize_eligible_origin(raw_origin).map_err(|e| format!("origin: {e}"))?;
            let req = DeadboltRequest {
                v: DEADBOLT_PROTO_V,
                command: DeadboltCommand::SiteLogins { origin },
                profile: None,
                trace: None,
            };
            let mut payload =
                serde_json::to_string(&req).map_err(|e| format!("encode deadbolt req: {e}"))?;
            payload.push('\n');

            let stream = UnixStream::connect(sock)
                .await
                .map_err(|e| format!("connect deadbolt mock: {e}"))?;
            let (r, mut w) = stream.into_split();
            w.write_all(payload.as_bytes())
                .await
                .map_err(|e| format!("write deadbolt req: {e}"))?;
            let mut reader = BufReader::new(r);
            let mut line = String::new();
            reader
                .read_line(&mut line)
                .await
                .map_err(|e| format!("read deadbolt reply: {e}"))?;
            let msg: DeadboltMessage = serde_json::from_str(line.trim())
                .map_err(|e| format!("decode deadbolt reply: {e}"))?;
            match msg {
                DeadboltMessage::Ok {
                    reply: DeadboltReply::SiteLogins { logins, .. },
                } => Ok(logins.len()),
                other => Err(format!("unexpected deadbolt reply: {other:?}")),
            }
        }

        // Warmup 20 requests
        for _ in 0..20 {
            let _ = rpc_list_logins(&sock_path, "https://github.com").await?;
        }
        let mut samples = Vec::with_capacity(200);
        for _ in 0..200 {
            let t0 = Instant::now();
            let count = rpc_list_logins(&sock_path, "https://github.com").await?;
            let elapsed_us = t0.elapsed().as_nanos() as f64 / 1_000.0;
            black_box(count);
            samples.push(elapsed_us);
        }
        let _ = server.await;
        Ok::<Vec<f64>, String>(samples)
    })?;
    out.push(BenchEntry::from_samples(
        "deadbolt/unix_daemon_rtt",
        "us",
        1,
        daemon_samples,
        None,
    ));

    Ok(())
}
