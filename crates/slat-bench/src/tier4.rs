use crate::BenchEntry;
use serde_json::{Value, json};
use slat_app::engine_host::EngineSpawner;
use slat_app::{EngineBackend, RealEngineHost};
use slat_core::{Modifiers, SlatId};
use slat_ipc::{EngineMsg, HostMsg};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;

fn make_spawner(engine_bin: &Path) -> EngineSpawner {
    let bin = engine_bin.to_path_buf();
    Arc::new(move |sock, prof| {
        Command::new(&bin)
            .arg("--socket")
            .arg(sock)
            .arg("--profile-dir")
            .arg(prof)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("spawn {}: {e}", bin.display()))
    })
}

fn http_get_body(base_url: &str, path: &str) -> Result<String, String> {
    let host_port = base_url
        .strip_prefix("http://")
        .ok_or_else(|| format!("expected http:// base_url, got {base_url}"))?
        .trim_end_matches('/');
    let mut stream =
        TcpStream::connect(host_port).map_err(|e| format!("connect {host_port}: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write {path}: {e}"))?;
    let mut resp = String::new();
    stream
        .read_to_string(&mut resp)
        .map_err(|e| format!("read {path}: {e}"))?;
    let body = resp
        .split_once("\r\n\r\n")
        .map_or(resp.as_str(), |(_, b)| b)
        .to_string();
    Ok(body)
}

/// Sums RSS (in KiB) of `root_pid` and all descendant processes via `/bin/ps`.
fn process_tree_rss_kib(root_pid: u32) -> (u64, usize) {
    let Ok(out) = Command::new("/bin/ps")
        .args(["-eo", "pid=,ppid=,rss="])
        .output()
    else {
        return (0, 0);
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut rss_map: HashMap<u32, u64> = HashMap::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(p), Some(pp), Some(r)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if let (Ok(pid), Ok(ppid), Ok(rss)) =
            (p.parse::<u32>(), pp.parse::<u32>(), r.parse::<u64>())
        {
            children_map.entry(ppid).or_default().push(pid);
            rss_map.insert(pid, rss);
        }
    }
    let mut stack = vec![root_pid];
    let mut seen = HashSet::new();
    let mut total_kib = 0u64;
    while let Some(pid) = stack.pop() {
        if !seen.insert(pid) {
            continue;
        }
        if let Some(&rss) = rss_map.get(&pid) {
            total_kib += rss;
        }
        if let Some(kids) = children_map.get(&pid) {
            stack.extend(kids.iter().copied());
        }
    }
    (total_kib, seen.len())
}

fn process_rss_only_kib(pid: u32) -> u64 {
    let Ok(out) = Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
    else {
        return 0;
    };
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<u64>()
        .unwrap_or(0)
}

pub fn run(
    engine_bin: &Path,
    base_url: &str,
    filter_dir: &Path,
) -> Result<Vec<BenchEntry>, String> {
    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| format!("tokio rt: {e}"))?,
    );
    let mut out = Vec::new();
    let static_url = format!("{}/static", base_url.trim_end_matches('/'));
    let heavy_url = format!("{}/heavy", base_url.trim_end_matches('/'));
    let scroll_url = format!("{}/scroll", base_url.trim_end_matches('/'));

    // 1. Cold launch -> EngineMsg::Ready -> first painted IOSurface frame (10 runs)
    let mut ready_ms_samples = Vec::with_capacity(10);
    let mut first_frame_ms_samples = Vec::with_capacity(10);
    for run_idx in 0..10usize {
        let tmp = TempDir::new().map_err(|e| format!("TempDir cold {run_idx}: {e}"))?;
        let sock = tmp.path().join("ipc.sock");
        let prof = tmp.path().join("profile");
        std::fs::create_dir_all(&prof).map_err(|e| format!("mkdir prof: {e}"))?;

        let t0 = Instant::now();
        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            sock,
            prof,
            filter_dir.to_path_buf(),
            make_spawner(engine_bin),
        )?;
        let sid = SlatId(1);
        let surf = host.surface_for(sid);
        let init_rev = surf.revision();
        host.send(HostMsg::CreateSlat {
            slat_id: sid,
            url: static_url.clone(),
            width_pt: 800.0,
            height_pt: 600.0,
            scale: 2.0,
            container_id: None,
        });

        let mut ready_ms: Option<f64> = None;
        let mut frame_ms: Option<f64> = None;
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline && (ready_ms.is_none() || frame_ms.is_none()) {
            for ev in host.drain_events() {
                if matches!(ev, EngineMsg::Ready { .. }) && ready_ms.is_none() {
                    ready_ms = Some(t0.elapsed().as_nanos() as f64 / 1_000_000.0);
                }
            }
            if frame_ms.is_none() && host.surface_revision(sid) > init_rev {
                frame_ms = Some(t0.elapsed().as_nanos() as f64 / 1_000_000.0);
            }
            if ready_ms.is_none() || frame_ms.is_none() {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        host.shutdown();
        let r =
            ready_ms.ok_or_else(|| format!("cold run {run_idx}: timed out waiting for Ready"))?;
        let f = frame_ms
            .ok_or_else(|| format!("cold run {run_idx}: timed out waiting for first frame"))?;
        ready_ms_samples.push(r);
        first_frame_ms_samples.push(f);
    }
    out.push(BenchEntry::from_samples(
        "e2e/cold_launch_ready_ms",
        "ms",
        1,
        ready_ms_samples,
        None,
    ));
    out.push(BenchEntry::from_samples(
        "e2e/cold_launch_first_frame_ms",
        "ms",
        1,
        first_frame_ms_samples,
        None,
    ));

    // 2. Physical memory footprint at idle, 1 Slat, 5 Slats, 10 Slats
    {
        let tmp = TempDir::new().map_err(|e| format!("TempDir mem: {e}"))?;
        let sock = tmp.path().join("ipc.sock");
        let prof = tmp.path().join("profile");
        std::fs::create_dir_all(&prof).map_err(|e| format!("mkdir prof: {e}"))?;
        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            sock,
            prof,
            filter_dir.to_path_buf(),
            make_spawner(engine_bin),
        )?;
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut ready = false;
        while Instant::now() < deadline && !ready {
            for ev in host.drain_events() {
                if matches!(ev, EngineMsg::Ready { .. }) {
                    ready = true;
                }
            }
            if !ready {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if !ready {
            host.shutdown();
            return Err("memory bench: timed out waiting for Ready".to_string());
        }
        std::thread::sleep(Duration::from_millis(400));

        let host_pid = std::process::id();
        let mut measure_stage = |host_ref: &RealEngineHost, stage_name: &str| {
            let host_kib = process_rss_only_kib(host_pid);
            let (eng_kib, eng_procs) = host_ref
                .child_pid()
                .map(process_tree_rss_kib)
                .unwrap_or((0, 0));
            let total_mib = ((host_kib + eng_kib) as f64) / 1024.0;
            out.push(BenchEntry::from_samples(
                format!("e2e/memory_{stage_name}_mib"),
                "MiB",
                1,
                vec![total_mib],
                Some(json!({
                    "host_rss_mib": (host_kib as f64) / 1024.0,
                    "engine_tree_rss_mib": (eng_kib as f64) / 1024.0,
                    "engine_process_count": eng_procs,
                })),
            ));
        };

        measure_stage(&host, "idle");

        let mut opened = 0usize;
        let mut init_revs: HashMap<usize, u64> = HashMap::new();
        for &(target_slats, label) in &[(1usize, "1_slat"), (5, "5_slats"), (10, "10_slats")] {
            while opened < target_slats {
                opened += 1;
                let sid = SlatId(opened as u64);
                let surf = host.surface_for(sid);
                init_revs.insert(opened, surf.revision());
                host.send(HostMsg::CreateSlat {
                    slat_id: sid,
                    url: format!("{static_url}?s={opened}"),
                    width_pt: 800.0,
                    height_pt: 600.0,
                    scale: 2.0,
                    container_id: None,
                });
            }
            let wait_until = Instant::now() + Duration::from_secs(20);
            while Instant::now() < wait_until {
                let _ = host.drain_events();
                let all_painted = (1..=target_slats).all(|idx| {
                    let base = init_revs.get(&idx).copied().unwrap_or(0);
                    host.surface_revision(SlatId(idx as u64)) > base
                });
                if all_painted {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(Duration::from_millis(500));
            measure_stage(&host, label);
        }
        host.shutdown();
    }

    // 3. Heavy local page load + adblock interception latency (5 runs, confirm 0 blocked server hits)
    {
        let tmp = TempDir::new().map_err(|e| format!("TempDir heavy: {e}"))?;
        let sock = tmp.path().join("ipc.sock");
        let prof = tmp.path().join("profile");
        std::fs::create_dir_all(&prof).map_err(|e| format!("mkdir prof: {e}"))?;
        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            sock,
            prof,
            filter_dir.to_path_buf(),
            make_spawner(engine_bin),
        )?;
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut ready = false;
        while Instant::now() < deadline && !ready {
            for ev in host.drain_events() {
                if matches!(ev, EngineMsg::Ready { .. }) {
                    ready = true;
                }
            }
            if !ready {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if !ready {
            host.shutdown();
            return Err("heavy bench: timed out waiting for Ready".to_string());
        }

        let mut heavy_samples = Vec::with_capacity(5);
        let mut total_server_blocked_hits = 0u64;
        let mut max_ipc_blocked = 0u64;
        for run_idx in 0..5usize {
            let _ = http_get_body(base_url, "/reset")?;
            let sid = SlatId((run_idx + 1) as u64);
            let _ = host.surface_for(sid);
            let t0 = Instant::now();
            host.send(HostMsg::CreateSlat {
                slat_id: sid,
                url: format!("{heavy_url}?r={run_idx}"),
                width_pt: 1024.0,
                height_pt: 768.0,
                scale: 2.0,
                container_id: None,
            });
            let mut done_ms: Option<f64> = None;
            let mut run_blocked = 0u64;
            let wait_until = Instant::now() + Duration::from_secs(20);
            while Instant::now() < wait_until && done_ms.is_none() {
                for ev in host.drain_events() {
                    match ev {
                        EngineMsg::SlatMeta {
                            slat_id,
                            title,
                            is_loading,
                            ..
                        } if slat_id == sid && title == "Slat Bench Heavy Done" && !is_loading => {
                            done_ms = Some(t0.elapsed().as_nanos() as f64 / 1_000_000.0);
                        }
                        EngineMsg::SlatBlockedCount {
                            slat_id,
                            total_blocked,
                        } if slat_id == sid => {
                            run_blocked = run_blocked.max(total_blocked);
                        }
                        _ => {}
                    }
                }
                if done_ms.is_none() {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            host.send(HostMsg::CloseSlat { slat_id: sid });
            let ms = done_ms
                .ok_or_else(|| format!("heavy run {run_idx}: timed out waiting for load done"))?;
            heavy_samples.push(ms);
            max_ipc_blocked = max_ipc_blocked.max(run_blocked);

            let stats_body = http_get_body(base_url, "/stats")?;
            let stats_val: Value =
                serde_json::from_str(&stats_body).map_err(|e| format!("parse /stats: {e}"))?;
            let server_blocked = stats_val
                .get("blocked_hits")
                .and_then(Value::as_u64)
                .unwrap_or(u64::MAX);
            total_server_blocked_hits += server_blocked;
        }
        host.shutdown();
        if total_server_blocked_hits != 0 {
            return Err(format!(
                "adblock leak: fixture_server recorded {total_server_blocked_hits} hits on blocked endpoints!"
            ));
        }
        out.push(BenchEntry::from_samples(
            "e2e/heavy_page_adblock_ms",
            "ms",
            1,
            heavy_samples,
            Some(json!({
                "server_blocked_hits": total_server_blocked_hits,
                "ipc_blocked_count_per_load": max_ipc_blocked,
            })),
        ));
    }

    // 4. OSR 60Hz & 120Hz scroll frame pacing
    {
        let tmp = TempDir::new().map_err(|e| format!("TempDir scroll: {e}"))?;
        let sock = tmp.path().join("ipc.sock");
        let prof = tmp.path().join("profile");
        std::fs::create_dir_all(&prof).map_err(|e| format!("mkdir prof: {e}"))?;
        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            sock,
            prof,
            filter_dir.to_path_buf(),
            make_spawner(engine_bin),
        )?;
        let sid = SlatId(1);
        let surf = host.surface_for(sid);
        let init_rev = surf.revision();
        host.send(HostMsg::CreateSlat {
            slat_id: sid,
            url: scroll_url.clone(),
            width_pt: 1024.0,
            height_pt: 768.0,
            scale: 2.0,
            container_id: None,
        });
        let wait_until = Instant::now() + Duration::from_secs(20);
        let mut loaded = false;
        while Instant::now() < wait_until && (!loaded || host.surface_revision(sid) <= init_rev) {
            for ev in host.drain_events() {
                if let EngineMsg::SlatMeta {
                    slat_id,
                    is_loading,
                    ..
                } = ev
                    && slat_id == sid
                    && !is_loading
                {
                    loaded = true;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));

        for &(hz, label) in &[(60u32, "60hz"), (120u32, "120hz")] {
            let target_period_ms = 1000.0 / (hz as f64);
            let tick_dur = Duration::from_secs_f64(1.0 / (hz as f64));
            let total_ticks = (hz as usize) * 2; // 2 seconds
            let mut last_rev = host.surface_revision(sid);
            let mut frame_times: Vec<Instant> = Vec::with_capacity(total_ticks * 2);
            let run_start = Instant::now();
            for tick in 0..total_ticks {
                let dir = if (tick / (hz as usize / 2)).is_multiple_of(2) {
                    -48.0f32
                } else {
                    48.0f32
                };
                host.send(HostMsg::WheelEvent {
                    slat_id: sid,
                    x: 512.0,
                    y: 384.0,
                    delta_x: 0.0,
                    delta_y: dir,
                    modifiers: Modifiers::default(),
                });
                let next_tick = run_start + tick_dur * ((tick + 1) as u32);
                while Instant::now() < next_tick {
                    let _ = host.drain_events();
                    let rev = host.surface_revision(sid);
                    if rev > last_rev {
                        last_rev = rev;
                        frame_times.push(Instant::now());
                    }
                    std::thread::sleep(Duration::from_micros(500));
                }
            }
            let total_secs = run_start.elapsed().as_secs_f64();
            let mut intervals_ms = Vec::new();
            for pair in frame_times.windows(2) {
                intervals_ms.push(pair[1].duration_since(pair[0]).as_nanos() as f64 / 1_000_000.0);
            }
            let dropped = intervals_ms
                .iter()
                .filter(|&&dt| dt > target_period_ms * 1.5)
                .count();
            let achieved_fps = if total_secs > 0.0 {
                (frame_times.len() as f64) / total_secs
            } else {
                0.0
            };
            out.push(BenchEntry::from_samples(
                format!("e2e/scroll_pacing_{label}_interval_ms"),
                "ms",
                1,
                intervals_ms,
                Some(json!({
                    "target_hz": hz,
                    "frames_received": frame_times.len(),
                    "achieved_fps": achieved_fps,
                    "dropped_frames": dropped,
                })),
            ));
        }
        host.shutdown();
    }

    // 5. Simulated engine crash (SIGKILL) -> auto-recovery -> first re-painted IOSurface frame (5 runs)
    {
        let mut recovery_samples = Vec::with_capacity(5);
        for run_idx in 0..5usize {
            let tmp = TempDir::new().map_err(|e| format!("TempDir crash {run_idx}: {e}"))?;
            let sock = tmp.path().join("ipc.sock");
            let prof = tmp.path().join("profile");
            std::fs::create_dir_all(&prof).map_err(|e| format!("mkdir prof: {e}"))?;
            let mut host = RealEngineHost::start_with_config(
                Arc::clone(&rt),
                sock,
                prof,
                filter_dir.to_path_buf(),
                make_spawner(engine_bin),
            )?;
            let sid = SlatId(1);
            let surf = host.surface_for(sid);
            let init_rev = surf.revision();
            host.send(HostMsg::CreateSlat {
                slat_id: sid,
                url: static_url.clone(),
                width_pt: 800.0,
                height_pt: 600.0,
                scale: 2.0,
                container_id: None,
            });
            let init_deadline = Instant::now() + Duration::from_secs(20);
            let mut init_ready = false;
            while Instant::now() < init_deadline
                && (!init_ready || host.surface_revision(sid) <= init_rev)
            {
                for ev in host.drain_events() {
                    if matches!(ev, EngineMsg::Ready { .. }) {
                        init_ready = true;
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let pre_crash_rev = host.surface_revision(sid);
            let victim_pid = host
                .child_pid()
                .ok_or_else(|| format!("crash run {run_idx}: missing child_pid"))?;
            let _ = host.drain_events();

            let t0 = Instant::now();
            let _ = Command::new("/bin/kill")
                .args(["-9", &victim_pid.to_string()])
                .status();

            let mut saw_crashed = false;
            let mut saw_new_ready = false;
            let mut recovered_ms: Option<f64> = None;
            let mut seen_events: Vec<String> = Vec::new();
            let wait_until = Instant::now() + Duration::from_secs(25);
            while Instant::now() < wait_until && recovered_ms.is_none() {
                for ev in host.drain_events() {
                    if seen_events.len() < 12 {
                        seen_events.push(format!("{ev:?}"));
                    }
                    match ev {
                        EngineMsg::SlatCrashed { .. } => saw_crashed = true,
                        EngineMsg::Ready { .. } if saw_crashed => saw_new_ready = true,
                        _ => {}
                    }
                }
                if saw_new_ready && host.surface_revision(sid) > pre_crash_rev {
                    recovered_ms = Some(t0.elapsed().as_nanos() as f64 / 1_000_000.0);
                } else {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            let connected_now = host.is_connected();
            let rev_now = host.surface_revision(sid);
            let child_now = host.child_pid();
            host.shutdown();
            let ms = recovered_ms.ok_or_else(|| {
                format!(
                    "crash run {run_idx}: timed out (victim={victim_pid}, child_now={child_now:?}, connected={connected_now}, pre_rev={pre_crash_rev}, rev_now={rev_now}, crashed={saw_crashed}, ready={saw_new_ready}, events={seen_events:?})"
                )
            })?;
            recovery_samples.push(ms);
        }
        out.push(BenchEntry::from_samples(
            "e2e/crash_recovery_ms",
            "ms",
            1,
            recovery_samples,
            None,
        ));
    }

    Ok(out)
}
