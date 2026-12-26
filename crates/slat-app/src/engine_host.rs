//! Abstraction over the CEF OSR sidecar (`RealEngineHost` and `MockEngineHost`).

use rune::{Key, KeyEvent, Mods, NativeSurface, PointerEvent, Waker, WheelEvent};
use slat_core::{HintTarget, Modifiers, SlatId};
use slat_ipc::protocol::{KeyEventKind, MouseButton, PointerEventKind};
use slat_ipc::{EngineMsg, HostMsg, IpcListener, MachSurfacePipe, default_socket_path};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::sync::mpsc as tokio_mpsc;

/// Hook to spawn `Slat Engine.app` (or a mock sidecar process in tests).
pub type EngineSpawner = Arc<dyn Fn(&Path, &Path) -> Result<Child, String> + Send + Sync>;

#[derive(Debug, Clone)]
struct TrackedSlat {
    url: String,
    width_pt: f32,
    height_pt: f32,
    scale: f32,
    visible: bool,
    container_id: Option<String>,
}

/// Backend abstraction separating `SlatApp` from `Slat Engine.app` vs `--smoke` mocks.
pub trait EngineBackend: Send {
    fn send(&mut self, msg: HostMsg);
    fn drain_events(&mut self) -> Vec<EngineMsg>;
    fn surface_for(&mut self, slat_id: SlatId) -> NativeSurface;
    fn unregister_surface(&mut self, slat_id: SlatId);
    fn is_connected(&self) -> bool;
    fn set_waker(&mut self, waker: Waker);
    fn shutdown(&mut self);
}

/// Translates Rune modifier flags to IPC `Modifiers`.
pub fn rune_mods_to_ipc(mods: Mods) -> Modifiers {
    Modifiers {
        cmd: mods.cmd,
        shift: mods.shift,
        ctrl: mods.ctrl,
        opt: mods.alt,
    }
}

/// Translates a Rune `PointerEvent` into a Slat-local `HostMsg::PointerEvent`.
pub fn pointer_event_to_host_msg(
    slat_id: SlatId,
    kind: PointerEventKind,
    ev: PointerEvent,
    button: Option<MouseButton>,
    click_count: u32,
    mods: Mods,
) -> HostMsg {
    HostMsg::PointerEvent {
        slat_id,
        kind,
        x: ev.x.max(0.0),
        y: ev.y.max(0.0),
        button,
        click_count,
        modifiers: rune_mods_to_ipc(mods),
    }
}

/// Translates a Rune `WheelEvent` into a Slat-local `HostMsg::WheelEvent`.
pub fn wheel_event_to_host_msg(slat_id: SlatId, ev: WheelEvent) -> HostMsg {
    HostMsg::WheelEvent {
        slat_id,
        x: ev.x.max(0.0),
        y: ev.y.max(0.0),
        delta_x: ev.dx,
        delta_y: ev.dy,
        modifiers: rune_mods_to_ipc(ev.mods),
    }
}

/// Maps an ASCII character to its Windows virtual-key (`VK_*`) code expected by CEF.
pub fn char_to_windows_vk(ch: char) -> u32 {
    match ch {
        'a'..='z' => ch.to_ascii_uppercase() as u32,
        'A'..='Z' | '0'..='9' | ' ' => ch as u32,
        '!' => b'1' as u32,
        '@' => b'2' as u32,
        '#' => b'3' as u32,
        '$' => b'4' as u32,
        '%' => b'5' as u32,
        '^' => b'6' as u32,
        '&' => b'7' as u32,
        '*' => b'8' as u32,
        '(' => b'9' as u32,
        ')' => b'0' as u32,
        ';' | ':' => 0xBA,
        '=' | '+' => 0xBB,
        ',' | '<' => 0xBC,
        '-' | '_' => 0xBD,
        '.' | '>' => 0xBE,
        '/' | '?' => 0xBF,
        '`' | '~' => 0xC0,
        '[' | '{' => 0xDB,
        '\\' | '|' => 0xDC,
        ']' | '}' => 0xDD,
        '\'' | '"' => 0xDE,
        _ => ch as u32,
    }
}

/// Builds a synthetic `Escape` key event for `slat_id` (e.g. closing web modals/search bars).
pub fn escape_key_host_msg(slat_id: SlatId) -> HostMsg {
    HostMsg::KeyEvent {
        slat_id,
        kind: KeyEventKind::KeyDown,
        key: "Escape".to_string(),
        text: None,
        key_code: 0x1B,
        native_key_code: 53,
        modifiers: Modifiers::default(),
        is_repeat: false,
    }
}

/// Maps an ASCII character to its macOS Carbon hardware virtual-key (`kVK_*`) code.
pub fn char_to_macos_vk(ch: char) -> u32 {
    match ch.to_ascii_lowercase() {
        'a' => 0,
        's' => 1,
        'd' => 2,
        'f' => 3,
        'h' => 4,
        'g' => 5,
        'z' => 6,
        'x' => 7,
        'c' => 8,
        'v' => 9,
        'b' => 11,
        'q' => 12,
        'w' => 13,
        'e' => 14,
        'r' => 15,
        'y' => 16,
        't' => 17,
        '1' | '!' => 18,
        '2' | '@' => 19,
        '3' | '#' => 20,
        '4' | '$' => 21,
        '6' | '^' => 22,
        '5' | '%' => 23,
        '=' | '+' => 24,
        '9' | '(' => 25,
        '7' | '&' => 26,
        '-' | '_' => 27,
        '8' | '*' => 28,
        '0' | ')' => 29,
        ']' | '}' => 30,
        'o' => 31,
        'u' => 32,
        '[' | '{' => 33,
        'i' => 34,
        'p' => 35,
        'l' => 37,
        'j' => 38,
        '\'' | '"' => 39,
        'k' => 40,
        ';' | ':' => 41,
        '\\' | '|' => 42,
        ',' | '<' => 43,
        '/' | '?' => 44,
        'n' => 45,
        'm' => 46,
        '.' | '>' => 47,
        ' ' => 49,
        '`' | '~' => 50,
        _ => 0,
    }
}

/// Translates a Rune `KeyEvent` into a `HostMsg::KeyEvent` for Pass-through / WebInput forwarding.
pub fn key_event_to_host_msg(slat_id: SlatId, ev: &KeyEvent) -> HostMsg {
    let (key_name, text, key_code, native_key_code) = match &ev.key {
        Key::Text(s) => {
            let vk = s.chars().next().map(char_to_windows_vk).unwrap_or(0);
            let native = s.chars().next().map(char_to_macos_vk).unwrap_or(0);
            (s.clone(), Some(s.clone()), vk, native)
        }
        Key::Command(c) => (
            c.to_string(),
            None,
            char_to_windows_vk(*c),
            char_to_macos_vk(*c),
        ),
        Key::Enter => ("Enter".to_string(), Some("\r".to_string()), 0x0D, 36),
        Key::Backspace => ("Backspace".to_string(), None, 0x08, 51),
        Key::Delete => ("Delete".to_string(), None, 0x2E, 117),
        Key::Tab => ("Tab".to_string(), None, 0x09, 48),
        Key::Escape => ("Escape".to_string(), None, 0x1B, 53),
        Key::Left => ("ArrowLeft".to_string(), None, 0x25, 123),
        Key::Right => ("ArrowRight".to_string(), None, 0x27, 124),
        Key::Down => ("ArrowDown".to_string(), None, 0x28, 125),
        Key::Up => ("ArrowUp".to_string(), None, 0x26, 126),
        Key::Home => ("Home".to_string(), None, 0x24, 115),
        Key::End => ("End".to_string(), None, 0x23, 119),
        Key::PageUp => ("PageUp".to_string(), None, 0x21, 116),
        Key::PageDown => ("PageDown".to_string(), None, 0x22, 121),
        other => (format!("{other:?}"), None, 0, 0),
    };
    HostMsg::KeyEvent {
        slat_id,
        kind: KeyEventKind::KeyDown,
        key: key_name,
        text,
        key_code,
        native_key_code,
        modifiers: rune_mods_to_ipc(ev.mods),
        is_repeat: false,
    }
}

/// Resolves the `slat-engine` executable inside `Slat Engine.app` or Cargo target paths.
pub fn locate_engine_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("SLAT_ENGINE_BIN") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for candidate in [
            dir.join("Slat Engine.app/Contents/MacOS/slat-engine"),
            dir.join("../Resources/Slat Engine.app/Contents/MacOS/slat-engine"),
            dir.join("slat-engine"),
        ] {
            if candidate.is_file() {
                return Some(candidate.canonicalize().unwrap_or(candidate));
            }
        }
    }
    for rel in [
        "target/release/Slat Engine.app/Contents/MacOS/slat-engine",
        "target/debug/Slat Engine.app/Contents/MacOS/slat-engine",
        "../../target/release/Slat Engine.app/Contents/MacOS/slat-engine",
        "../../target/debug/Slat Engine.app/Contents/MacOS/slat-engine",
    ] {
        let p = Path::new(rel);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    None
}

fn default_profile_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support/slat/profile"))
        .unwrap_or_else(|| std::env::temp_dir().join("slat-profile"))
}

/// Production `EngineBackend` managing `Slat Engine.app`, `AF_UNIX` NDJSON, and `MachSurfacePipe`.
pub struct RealEngineHost {
    rt: Arc<Runtime>,
    mach_pipe: Arc<MachSurfacePipe>,
    surfaces: Mutex<HashMap<SlatId, NativeSurface>>,
    tracked_slats: Arc<Mutex<HashMap<SlatId, TrackedSlat>>>,
    shutting_down: Arc<AtomicBool>,
    out_tx: Option<tokio_mpsc::UnboundedSender<HostMsg>>,
    in_rx: mpsc::Receiver<EngineMsg>,
    waker: Arc<Mutex<Option<Waker>>>,
    connected: Arc<Mutex<bool>>,
    child: Arc<Mutex<Option<Child>>>,
    io_task: Option<tokio::task::JoinHandle<()>>,
    socket_path: PathBuf,
    profile_dir: PathBuf,
    filter_dir: PathBuf,
}

impl RealEngineHost {
    pub fn start(rt: Arc<Runtime>, widevine_cdm_path: Option<PathBuf>) -> Result<Self, String> {
        let pid = std::process::id();
        let socket_path = default_socket_path(pid)
            .unwrap_or_else(|| std::env::temp_dir().join(format!("slat-engine-{pid}.sock")));
        let profile_dir = default_profile_dir();
        let filter_dir = slat_privacy::default_filter_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("slat-filters"));
        let engine_bin = locate_engine_binary().ok_or_else(|| {
            "Slat Engine.app not found; run ./scripts/build-engine-bundle.sh first".to_string()
        })?;
        let wv_spawn = widevine_cdm_path.filter(|p| p.exists());
        let wv_hello = wv_spawn.clone();
        let spawner: EngineSpawner = Arc::new(move |sock, prof| {
            let mut cmd = Command::new(&engine_bin);
            cmd.arg("--socket").arg(sock).arg("--profile-dir").arg(prof);
            if let Some(ref wv) = wv_spawn {
                cmd.arg("--widevine-cdm-path").arg(wv);
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|e| format!("spawn {}: {e}", engine_bin.display()))
        });
        Self::start_with_config_widevine(
            rt,
            socket_path,
            profile_dir,
            filter_dir,
            wv_hello,
            spawner,
        )
    }

    pub fn start_with_config(
        rt: Arc<Runtime>,
        socket_path: PathBuf,
        profile_dir: PathBuf,
        filter_dir: PathBuf,
        spawner: EngineSpawner,
    ) -> Result<Self, String> {
        Self::start_with_config_widevine(rt, socket_path, profile_dir, filter_dir, None, spawner)
    }

    pub fn start_with_config_widevine(
        rt: Arc<Runtime>,
        socket_path: PathBuf,
        profile_dir: PathBuf,
        filter_dir: PathBuf,
        widevine_cdm_path: Option<PathBuf>,
        spawner: EngineSpawner,
    ) -> Result<Self, String> {
        let mach_pipe =
            Arc::new(MachSurfacePipe::new().map_err(|e| format!("MachSurfacePipe: {e}"))?);
        let mach_service = mach_pipe.service_name().to_string();

        let mut listener = Some({
            let _guard = rt.enter();
            IpcListener::bind(&socket_path).map_err(|e| format!("IpcListener::bind: {e}"))?
        });

        let initial_child = (spawner)(&socket_path, &profile_dir)?;

        let (out_tx, mut out_rx) = tokio_mpsc::unbounded_channel::<HostMsg>();
        let (in_tx, in_rx) = mpsc::channel::<EngineMsg>();
        let waker_slot: Arc<Mutex<Option<Waker>>> = Arc::new(Mutex::new(None));
        let connected = Arc::new(Mutex::new(false));
        let tracked_slats: Arc<Mutex<HashMap<SlatId, TrackedSlat>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let shutting_down = Arc::new(AtomicBool::new(false));
        let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(Some(initial_child)));

        let waker_clone = Arc::clone(&waker_slot);
        let connected_clone = Arc::clone(&connected);
        let tracked_clone = Arc::clone(&tracked_slats);
        let shutdown_clone = Arc::clone(&shutting_down);
        let child_clone = Arc::clone(&child_slot);
        let sock_clone = socket_path.clone();
        let prof_clone = profile_dir.clone();
        let filt_clone = filter_dir.clone();

        let io_task = rt.spawn(async move {
            let mut generation: u64 = 0;
            loop {
                if shutdown_clone.load(Ordering::SeqCst) {
                    break;
                }
                let Some(ref current_listener) = listener else {
                    break;
                };
                let Ok((mut reader, mut writer)) =
                    current_listener.accept::<EngineMsg, HostMsg>().await
                else {
                    if shutdown_clone.load(Ordering::SeqCst) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                if shutdown_clone.load(Ordering::SeqCst) {
                    break;
                }

                if let Ok(mut c) = connected_clone.lock() {
                    *c = true;
                }

                let hello = HostMsg::Hello {
                    mach_service: mach_service.clone(),
                    profile_dir: prof_clone.clone(),
                    filter_dir: filt_clone.clone(),
                    widevine_cdm_path: widevine_cdm_path.clone(),
                };
                if writer.send(&hello).await.is_err() {
                    if let Ok(mut c) = connected_clone.lock() {
                        *c = false;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }

                if generation > 0 {
                    let mut snapshot: Vec<(SlatId, TrackedSlat)> = tracked_clone
                        .lock()
                        .map(|g| g.iter().map(|(k, v)| (*k, v.clone())).collect())
                        .unwrap_or_default();
                    snapshot.sort_by_key(|(id, _)| id.0);
                    for (slat_id, st) in snapshot {
                        let create = HostMsg::CreateSlat {
                            slat_id,
                            url: st.url,
                            width_pt: st.width_pt,
                            height_pt: st.height_pt,
                            scale: st.scale,
                            container_id: st.container_id,
                        };
                        let vis = HostMsg::SetVisibility {
                            slat_id,
                            visible: st.visible,
                            width_pt: st.width_pt,
                            height_pt: st.height_pt,
                            scale: st.scale,
                        };
                        if writer.send(&create).await.is_err() || writer.send(&vis).await.is_err() {
                            break;
                        }
                    }
                }

                if let Ok(guard) = waker_clone.lock()
                    && let Some(ref w) = *guard
                {
                    w();
                }

                let mut disconnect_expected = false;
                loop {
                    tokio::select! {
                        maybe_out = out_rx.recv() => {
                            match maybe_out {
                                Some(msg) => {
                                    let is_shutdown = matches!(msg, HostMsg::Shutdown);
                                    if is_shutdown {
                                        shutdown_clone.store(true, Ordering::SeqCst);
                                        disconnect_expected = true;
                                    }
                                    if writer.send(&msg).await.is_err() || is_shutdown {
                                        break;
                                    }
                                }
                                None => {
                                    disconnect_expected = true;
                                    break;
                                }
                            }
                        }
                        incoming = reader.recv() => {
                            match incoming {
                                Ok(Some(msg)) => {
                                    if let EngineMsg::SlatMeta { slat_id, ref url, .. } = msg
                                        && !url.is_empty()
                                        && let Ok(mut guard) = tracked_clone.lock()
                                        && let Some(st) = guard.get_mut(&slat_id)
                                    {
                                        st.url = url.clone();
                                    }
                                    let _ = in_tx.send(msg);
                                    if let Ok(guard) = waker_clone.lock()
                                        && let Some(ref w) = *guard
                                    {
                                        w();
                                    }
                                }
                                Ok(None) | Err(_) => {
                                    break;
                                }
                            }
                        }
                    }
                }

                if let Ok(mut c) = connected_clone.lock() {
                    *c = false;
                }
                if disconnect_expected || shutdown_clone.load(Ordering::SeqCst) {
                    break;
                }

                // Unexpected disconnect/crash: reap previous sidecar, mark Slats crashed, and respawn.
                if let Ok(mut guard) = child_clone.lock()
                    && let Some(mut old_child) = guard.take()
                {
                    let _ = old_child.kill();
                    let _ = old_child.wait();
                }
                let mut ids: Vec<SlatId> = tracked_clone
                    .lock()
                    .map(|g| g.keys().copied().collect())
                    .unwrap_or_default();
                ids.sort_by_key(|id| id.0);
                for slat_id in ids {
                    let _ = in_tx.send(EngineMsg::SlatCrashed { slat_id });
                }
                if let Ok(guard) = waker_clone.lock()
                    && let Some(ref w) = *guard
                {
                    w();
                }

                tokio::time::sleep(Duration::from_millis(50)).await;
                if shutdown_clone.load(Ordering::SeqCst) {
                    break;
                }
                drop(listener.take());
                let Ok(new_listener) = IpcListener::bind(&sock_clone) else {
                    break;
                };
                listener = Some(new_listener);
                match (spawner)(&sock_clone, &prof_clone) {
                    Ok(mut new_child) => {
                        if shutdown_clone.load(Ordering::SeqCst) {
                            let _ = new_child.kill();
                            let _ = new_child.wait();
                            break;
                        }
                        if let Ok(mut guard) = child_clone.lock() {
                            *guard = Some(new_child);
                        }
                        generation += 1;
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            rt,
            mach_pipe,
            surfaces: Mutex::new(HashMap::new()),
            tracked_slats,
            shutting_down,
            out_tx: Some(out_tx),
            in_rx,
            waker: waker_slot,
            connected,
            child: child_slot,
            io_task: Some(io_task),
            socket_path,
            profile_dir,
            filter_dir,
        })
    }

    pub fn paths(&self) -> (&Path, &Path, &Path) {
        (&self.socket_path, &self.profile_dir, &self.filter_dir)
    }

    fn record_outbound(&self, msg: &HostMsg) {
        let mut guard = self.tracked_slats.lock().unwrap_or_else(|e| e.into_inner());
        match msg {
            HostMsg::CreateSlat {
                slat_id,
                url,
                width_pt,
                height_pt,
                scale,
                container_id,
            } => {
                guard.insert(
                    *slat_id,
                    TrackedSlat {
                        url: url.clone(),
                        width_pt: *width_pt,
                        height_pt: *height_pt,
                        scale: *scale,
                        visible: true,
                        container_id: container_id.clone(),
                    },
                );
            }
            HostMsg::Navigate { slat_id, url } => {
                if let Some(st) = guard.get_mut(slat_id) {
                    st.url = url.clone();
                }
            }
            HostMsg::SetVisibility {
                slat_id,
                visible,
                width_pt,
                height_pt,
                scale,
            } => {
                if let Some(st) = guard.get_mut(slat_id) {
                    st.visible = *visible;
                    st.width_pt = *width_pt;
                    st.height_pt = *height_pt;
                    st.scale = *scale;
                }
            }
            HostMsg::CloseSlat { slat_id } => {
                guard.remove(slat_id);
            }
            HostMsg::Shutdown => {
                self.shutting_down.store(true, Ordering::SeqCst);
            }
            _ => {}
        }
    }
}

impl EngineBackend for RealEngineHost {
    fn send(&mut self, msg: HostMsg) {
        self.record_outbound(&msg);
        if let Some(ref tx) = self.out_tx {
            let _ = tx.send(msg);
        }
    }

    fn drain_events(&mut self) -> Vec<EngineMsg> {
        let mut out = Vec::new();
        while let Ok(ev) = self.in_rx.try_recv() {
            out.push(ev);
        }
        out
    }

    fn surface_for(&mut self, slat_id: SlatId) -> NativeSurface {
        let mut map = self.surfaces.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = map.get(&slat_id) {
            return existing.clone();
        }
        let surface = NativeSurface::new();
        if let Ok(guard) = self.waker.lock()
            && let Some(ref w) = *guard
        {
            surface.set_waker(w.clone());
        }
        self.mach_pipe.register_surface(slat_id, surface.clone());
        map.insert(slat_id, surface.clone());
        surface
    }

    fn unregister_surface(&mut self, slat_id: SlatId) {
        self.mach_pipe.unregister_surface(slat_id);
        self.surfaces
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&slat_id);
    }

    fn is_connected(&self) -> bool {
        self.connected.lock().map(|c| *c).unwrap_or(false)
    }

    fn set_waker(&mut self, waker: Waker) {
        if let Ok(mut guard) = self.waker.lock() {
            *guard = Some(waker.clone());
        }
        let map = self.surfaces.lock().unwrap_or_else(|e| e.into_inner());
        for s in map.values() {
            s.set_waker(waker.clone());
        }
    }

    fn shutdown(&mut self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        if let Some(tx) = self.out_tx.take() {
            let _ = tx.send(HostMsg::Shutdown);
        }
        if let Some(task) = self.io_task.take() {
            let _ = &self.rt;
            task.abort();
        }
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.mach_pipe.shutdown();
    }
}

impl Drop for RealEngineHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Deterministic in-memory `EngineBackend` for unit tests and `slat-app --smoke`.
pub struct MockEngineHost {
    pub sent: Vec<HostMsg>,
    pub sent_log: Arc<Mutex<Vec<HostMsg>>>,
    pub incoming: Arc<Mutex<VecDeque<EngineMsg>>>,
    pub surfaces: HashMap<SlatId, NativeSurface>,
    pub mock_hints: HashMap<SlatId, Vec<HintTarget>>,
    pub connected: bool,
    pub waker: Option<Waker>,
}

impl Default for MockEngineHost {
    fn default() -> Self {
        Self::new()
    }
}

impl MockEngineHost {
    pub fn new() -> Self {
        Self {
            sent: Vec::new(),
            sent_log: Arc::new(Mutex::new(Vec::new())),
            incoming: Arc::new(Mutex::new(VecDeque::new())),
            surfaces: HashMap::new(),
            mock_hints: HashMap::new(),
            connected: true,
            waker: None,
        }
    }

    pub fn sent_log(&self) -> Arc<Mutex<Vec<HostMsg>>> {
        Arc::clone(&self.sent_log)
    }

    pub fn incoming_handle(&self) -> Arc<Mutex<VecDeque<EngineMsg>>> {
        Arc::clone(&self.incoming)
    }

    pub fn push_event(&mut self, msg: EngineMsg) {
        if let Ok(mut q) = self.incoming.lock() {
            q.push_back(msg);
        }
        if let Some(ref w) = self.waker {
            w();
        }
    }

    pub fn set_hints(&mut self, slat_id: SlatId, hints: Vec<HintTarget>) {
        self.mock_hints.insert(slat_id, hints);
    }
}

impl EngineBackend for MockEngineHost {
    fn send(&mut self, msg: HostMsg) {
        match &msg {
            HostMsg::CreateSlat { slat_id, url, .. } => {
                let host = url::Url::parse(url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_else(|| url.clone());
                self.push_event(EngineMsg::SlatMeta {
                    slat_id: *slat_id,
                    url: url.clone(),
                    title: host,
                    is_loading: false,
                    can_go_back: false,
                    can_go_forward: false,
                });
            }
            HostMsg::Navigate { slat_id, url } => {
                let title = url::Url::parse(url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_else(|| url.clone());
                self.push_event(EngineMsg::SlatMeta {
                    slat_id: *slat_id,
                    url: url.clone(),
                    title,
                    is_loading: false,
                    can_go_back: true,
                    can_go_forward: false,
                });
            }
            HostMsg::ScanHints { slat_id } => {
                let hints = self.mock_hints.get(slat_id).cloned().unwrap_or_else(|| {
                    vec![
                        HintTarget {
                            id: 1,
                            x: 32.0,
                            y: 48.0,
                            width: 120.0,
                            height: 24.0,
                            tag: "a".to_string(),
                        },
                        HintTarget {
                            id: 2,
                            x: 180.0,
                            y: 96.0,
                            width: 96.0,
                            height: 28.0,
                            tag: "button".to_string(),
                        },
                    ]
                });
                self.push_event(EngineMsg::HintsScanned {
                    slat_id: *slat_id,
                    hints,
                });
            }
            HostMsg::ActivateHint {
                slat_id,
                target_id,
                new_slat,
            } => {
                let target_url = format!("https://hint-{target_id}.example.com/");
                if *new_slat {
                    self.push_event(EngineMsg::SlatOpenRequested {
                        source_slat_id: *slat_id,
                        url: target_url,
                    });
                } else {
                    self.push_event(EngineMsg::SlatMeta {
                        slat_id: *slat_id,
                        url: target_url,
                        title: format!("Hint {target_id}"),
                        is_loading: false,
                        can_go_back: true,
                        can_go_forward: false,
                    });
                }
            }
            HostMsg::Find { slat_id, query, .. } => {
                let count = if query.is_empty() { 0 } else { 3 };
                self.push_event(EngineMsg::FindResult {
                    slat_id: *slat_id,
                    count,
                    active_ordinal: u32::from(count > 0),
                });
            }
            HostMsg::BlurActiveInput { slat_id } => {
                self.push_event(EngineMsg::SlatInputFocus {
                    slat_id: *slat_id,
                    focused: false,
                });
            }
            _ => {}
        }
        if let Ok(mut log) = self.sent_log.lock() {
            log.push(msg.clone());
        }
        self.sent.push(msg);
    }

    fn drain_events(&mut self) -> Vec<EngineMsg> {
        self.incoming
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    fn surface_for(&mut self, slat_id: SlatId) -> NativeSurface {
        self.surfaces.entry(slat_id).or_default().clone()
    }

    fn unregister_surface(&mut self, slat_id: SlatId) {
        self.surfaces.remove(&slat_id);
    }

    fn is_connected(&self) -> bool {
        self.connected
    }

    fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    fn shutdown(&mut self) {
        if let Ok(mut log) = self.sent_log.lock() {
            log.push(HostMsg::Shutdown);
        }
        self.sent.push(HostMsg::Shutdown);
        self.connected = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tempfile::TempDir;
    use tokio::runtime::Builder;

    #[test]
    fn real_engine_host_recovers_from_sidecar_crash_and_restores_slats() {
        let rt = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        );
        let tmp = TempDir::new().unwrap();
        let socket_path = tmp.path().join("slat-engine-test.sock");
        let profile_dir = tmp.path().join("profile");
        let filter_dir = tmp.path().join("filters");

        let generation = Arc::new(AtomicUsize::new(0));
        let gen0_msgs = Arc::new(Mutex::new(Vec::<HostMsg>::new()));
        let gen1_msgs = Arc::new(Mutex::new(Vec::<HostMsg>::new()));
        let (crash_tx, crash_rx) = mpsc::channel::<()>();
        let crash_rx = Arc::new(Mutex::new(Some(crash_rx)));

        let gen_spawn = Arc::clone(&generation);
        let rt_spawn = Arc::clone(&rt);
        let g0 = Arc::clone(&gen0_msgs);
        let g1 = Arc::clone(&gen1_msgs);
        let crx = Arc::clone(&crash_rx);

        let spawner: EngineSpawner = Arc::new(move |sock, _prof| {
            let gen_idx = gen_spawn.fetch_add(1, Ordering::SeqCst);
            let sock = sock.to_path_buf();
            let g0 = Arc::clone(&g0);
            let g1 = Arc::clone(&g1);
            let crx = Arc::clone(&crx);

            rt_spawn.spawn(async move {
                let (mut reader, mut writer) = slat_ipc::connect::<HostMsg, EngineMsg>(&sock)
                    .await
                    .unwrap();
                if gen_idx == 0 {
                    writer.send(&EngineMsg::Ready { version: 1 }).await.unwrap();
                    let rx_signal = crx.lock().unwrap().take().unwrap();
                    while let Ok(Some(msg)) = reader.recv().await {
                        g0.lock().unwrap().push(msg);
                        if rx_signal.try_recv().is_ok() {
                            break;
                        }
                    }
                    // Simulate unexpected sidecar crash by dropping writer/reader without Shutdown.
                } else {
                    writer.send(&EngineMsg::Ready { version: 1 }).await.unwrap();
                    while let Ok(Some(msg)) = reader.recv().await {
                        let stop = matches!(msg, HostMsg::Shutdown);
                        g1.lock().unwrap().push(msg);
                        if stop {
                            break;
                        }
                    }
                }
            });

            Command::new("/bin/sleep")
                .arg("30")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("spawn sleep: {e}"))
        });

        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            socket_path,
            profile_dir,
            filter_dir,
            spawner,
        )
        .unwrap();

        for _ in 0..50 {
            if host.is_connected() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(host.is_connected());

        host.send(HostMsg::CreateSlat {
            slat_id: SlatId(1),
            url: "https://example.com".to_string(),
            width_pt: 780.0,
            height_pt: 720.0,
            scale: 2.0,
            container_id: None,
        });
        host.send(HostMsg::Navigate {
            slat_id: SlatId(1),
            url: "https://docs.rs".to_string(),
        });
        host.send(HostMsg::SetVisibility {
            slat_id: SlatId(1),
            visible: false,
            width_pt: 780.0,
            height_pt: 720.0,
            scale: 2.0,
        });

        for _ in 0..50 {
            if gen0_msgs.lock().unwrap().len() >= 4 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(gen0_msgs.lock().unwrap().len() >= 4);

        // Trigger simulated sidecar crash: send crash signal + one more message to wake recv().
        let _ = crash_tx.send(());
        host.send(HostMsg::BlurActiveInput { slat_id: SlatId(1) });

        let mut saw_crashed = false;
        for _ in 0..100 {
            for ev in host.drain_events() {
                if matches!(ev, EngineMsg::SlatCrashed { slat_id } if slat_id == SlatId(1)) {
                    saw_crashed = true;
                }
            }
            if saw_crashed
                && generation.load(Ordering::SeqCst) >= 2
                && host.is_connected()
                && gen1_msgs.lock().unwrap().len() >= 3
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        assert!(saw_crashed, "expected SlatCrashed event before respawn");
        assert_eq!(generation.load(Ordering::SeqCst), 2);
        let restored = gen1_msgs.lock().unwrap().clone();
        assert!(
            matches!(restored.first(), Some(HostMsg::Hello { .. })),
            "expected Hello first on respawn, got: {restored:?}"
        );
        assert!(
            restored.iter().any(|m| matches!(
                m,
                HostMsg::CreateSlat { slat_id, url, .. }
                    if *slat_id == SlatId(1) && url == "https://docs.rs"
            )),
            "expected CreateSlat replay with latest URL, got: {restored:?}"
        );
        assert!(
            restored.iter().any(|m| matches!(
                m,
                HostMsg::SetVisibility { slat_id, visible: false, .. }
                    if *slat_id == SlatId(1)
            )),
            "expected SetVisibility replay, got: {restored:?}"
        );

        host.shutdown();
    }

    #[test]
    fn key_event_maps_macos_native_vk_for_backspace_delete_and_navigation() {
        let cases = [
            (Key::Backspace, 0x08_u32, 51_u32),
            (Key::Delete, 0x2E, 117),
            (Key::Enter, 0x0D, 36),
            (Key::Tab, 0x09, 48),
            (Key::Escape, 0x1B, 53),
            (Key::Left, 0x25, 123),
            (Key::Right, 0x27, 124),
            (Key::Down, 0x28, 125),
            (Key::Up, 0x26, 126),
            (Key::Home, 0x24, 115),
            (Key::End, 0x23, 119),
            (Key::PageUp, 0x21, 116),
            (Key::PageDown, 0x22, 121),
        ];
        for (key, exp_vk, exp_native) in cases {
            let msg = key_event_to_host_msg(
                SlatId(1),
                &KeyEvent {
                    key: key.clone(),
                    mods: Mods::NONE,
                },
            );
            match msg {
                HostMsg::KeyEvent {
                    key_code,
                    native_key_code,
                    ..
                } => {
                    assert_eq!(key_code, exp_vk, "key_code mismatch for {key:?}");
                    assert_eq!(
                        native_key_code, exp_native,
                        "native_key_code mismatch for {key:?}"
                    );
                }
                other => panic!("unexpected msg: {other:?}"),
            }
        }
    }

    #[test]
    #[ignore = "requires built Slat Engine.app bundle"]
    fn live_rapid_resize_iosurface_zero_stale_frames() {
        let engine_bin = locate_engine_binary()
            .expect("Slat Engine.app binary must exist for live rapid-resize IOSurface test");
        let rt = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        );
        let tmp = TempDir::new().unwrap();
        let socket_path = tmp.path().join("resize-test.sock");
        let profile_dir = tmp.path().join("profile");
        let filter_dir = tmp.path().join("filters");
        let _ = std::fs::create_dir_all(&profile_dir);
        let _ = std::fs::create_dir_all(&filter_dir);

        let spawner: EngineSpawner = Arc::new(move |sock, prof| {
            Command::new(&engine_bin)
                .arg("--socket")
                .arg(sock)
                .arg("--profile-dir")
                .arg(prof)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("spawn slat-engine: {e}"))
        });

        let boot_start = std::time::Instant::now();
        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            socket_path,
            profile_dir,
            filter_dir,
            spawner,
        )
        .expect("start RealEngineHost");

        let conn_deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !host.is_connected() && std::time::Instant::now() < conn_deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(host.is_connected(), "slat-engine failed to connect");

        let slat_id = SlatId(1);
        let surface = host.surface_for(slat_id);
        let observed_sizes = Arc::new(Mutex::new(Vec::<(u64, [u32; 2])>::new()));
        let obs_clone = Arc::clone(&observed_sizes);
        let surf_clone = surface.clone();
        host.set_waker(Arc::new(move || {
            let rev = surf_clone.revision();
            if let Some((_, size)) = surf_clone.latest_transfer_and_display_size() {
                obs_clone.lock().unwrap().push((rev, size));
            }
        }));

        // Animated page so Viz produces continuous IOSurface frames across rapid resizes.
        let html = "<!doctype html><html><body style='margin:0;background:#1e293b'><div id='b' style='width:100vw;height:100vh'></div><script>let n=0;function f(){n++;document.getElementById('b').style.background=(n%2?'#0f172a':'#1e293b');requestAnimationFrame(f);}requestAnimationFrame(f);</script></body></html>";
        host.send(HostMsg::CreateSlat {
            slat_id,
            url: format!("data:text/html,{html}"),
            width_pt: 600.0,
            height_pt: 400.0,
            scale: 2.0,
            container_id: None,
        });

        let first_frame_deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut initial_latency_ms = None;
        while std::time::Instant::now() < first_frame_deadline {
            let _ = host.drain_events();
            let got = observed_sizes
                .lock()
                .unwrap()
                .iter()
                .any(|(_, [w, h])| w.abs_diff(1200) <= 2 && h.abs_diff(800) <= 2);
            if got {
                initial_latency_ms = Some(boot_start.elapsed().as_millis());
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let cold_ms = initial_latency_ms.expect("timed out waiting for initial 1200x800 IOSurface");
        println!("[slat-bench] cold-start to first 1200x800 IOSurface frame: {cold_ms} ms");

        // Burst rapid Strip/Tile resizes ending at 800x600@2x (1600x1200).
        let steps = [
            (700.0, 450.0),
            (900.0, 520.0),
            (520.0, 680.0),
            (1000.0, 600.0),
            (640.0, 480.0),
            (800.0, 600.0),
        ];
        for (i, (w, h)) in steps.iter().enumerate() {
            host.send(HostMsg::SetVisibility {
                slat_id,
                visible: true,
                width_pt: *w,
                height_pt: *h,
                scale: 2.0,
            });
            if i + 1 < steps.len() {
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        // Wait until slat-engine converges to (1600, 1200), then observe for 350ms to confirm
        // zero stale pre-resize frames sneak through afterwards.
        let mut converged_idx = None;
        let settle_deadline = std::time::Instant::now() + Duration::from_secs(8);
        while std::time::Instant::now() < settle_deadline {
            let _ = host.drain_events();
            let guard = observed_sizes.lock().unwrap();
            if let Some(pos) = guard
                .iter()
                .rposition(|(_, [w, h])| w.abs_diff(1600) <= 2 && h.abs_diff(1200) <= 2)
            {
                converged_idx = Some(pos);
                break;
            }
            drop(guard);
            std::thread::sleep(Duration::from_millis(10));
        }
        let start_check = converged_idx.expect("timed out waiting for final 1600x1200 IOSurface");
        std::thread::sleep(Duration::from_millis(350));
        let _ = host.drain_events();

        let post_resize_sizes: Vec<[u32; 2]> = observed_sizes
            .lock()
            .unwrap()
            .iter()
            .skip(start_check)
            .map(|(_, s)| *s)
            .collect();
        assert!(
            !post_resize_sizes.is_empty(),
            "expected post-resize IOSurface frames"
        );
        for [w, h] in &post_resize_sizes {
            assert!(
                w.abs_diff(1600) <= 2 && h.abs_diff(1200) <= 2,
                "stale mismatched IOSurface frame after resize convergence: {w}x{h} (expected 1600x1200); stream={post_resize_sizes:?}"
            );
        }
        println!(
            "[slat-bench] rapid-resize IOSurface verified ({} post-convergence frames, 0 stale)",
            post_resize_sizes.len()
        );

        host.shutdown();
    }

    #[test]
    #[ignore = "requires built Slat Engine.app bundle"]
    fn live_per_space_container_cookie_and_storage_isolation() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let engine_bin = locate_engine_binary()
            .expect("Slat Engine.app binary must exist for live container isolation test");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();

        let stop_srv = Arc::new(AtomicBool::new(false));
        let stop_srv_clone = Arc::clone(&stop_srv);
        let srv_thread = std::thread::spawn(move || {
            while !stop_srv_clone.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = [0u8; 2048];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let target = req
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or("/");
                        let body = if let Some(val) = target.strip_prefix("/set?v=") {
                            let safe: String =
                                val.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                            format!(
                                "<!doctype html><html><body><script>\
                                document.cookie='acct={safe}; path=/; SameSite=Lax';\
                                localStorage.setItem('who','{safe}');\
                                document.title='SET:{safe}';\
                                </script></body></html>"
                            )
                        } else if target.starts_with("/read") {
                            "<!doctype html><html><body><script>\
                            const ls=localStorage.getItem('who')||'none';\
                            const ck=document.cookie||'none';\
                            document.title='READ:'+ck+'|'+ls;\
                            </script></body></html>"
                                .to_string()
                        } else {
                            "<!doctype html><html><title>ok</title></html>".to_string()
                        };
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        let rt = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        );
        let tmp = TempDir::new().unwrap();
        let socket_path = tmp.path().join("container-test.sock");
        let profile_dir = tmp.path().join("profile");
        let filter_dir = tmp.path().join("filters");
        let _ = std::fs::create_dir_all(&profile_dir);
        let _ = std::fs::create_dir_all(&filter_dir);

        let spawner: EngineSpawner = Arc::new(move |sock, prof| {
            Command::new(&engine_bin)
                .arg("--socket")
                .arg(sock)
                .arg("--profile-dir")
                .arg(prof)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("spawn slat-engine: {e}"))
        });

        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            socket_path,
            profile_dir,
            filter_dir,
            spawner,
        )
        .expect("start RealEngineHost");

        let conn_deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !host.is_connected() && std::time::Instant::now() < conn_deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(host.is_connected(), "slat-engine failed to connect");

        let wait_title = |h: &mut RealEngineHost, target_sid: SlatId, prefix: &str| -> String {
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                for ev in h.drain_events() {
                    if let EngineMsg::SlatMeta { slat_id, title, .. } = ev
                        && slat_id == target_sid
                        && title.starts_with(prefix)
                    {
                        return title;
                    }
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            panic!("timed out waiting for title {prefix} on {target_sid:?}");
        };

        // 1. Seed distinct session cookies + localStorage across Work, Personal, and Shared.
        host.send(HostMsg::CreateSlat {
            slat_id: SlatId(1),
            url: format!("http://127.0.0.1:{port}/set?v=work"),
            width_pt: 800.0,
            height_pt: 600.0,
            scale: 2.0,
            container_id: Some("work".to_string()),
        });
        assert_eq!(wait_title(&mut host, SlatId(1), "SET:"), "SET:work");

        host.send(HostMsg::CreateSlat {
            slat_id: SlatId(2),
            url: format!("http://127.0.0.1:{port}/set?v=personal"),
            width_pt: 800.0,
            height_pt: 600.0,
            scale: 2.0,
            container_id: Some("personal".to_string()),
        });
        assert_eq!(wait_title(&mut host, SlatId(2), "SET:"), "SET:personal");

        host.send(HostMsg::CreateSlat {
            slat_id: SlatId(3),
            url: format!("http://127.0.0.1:{port}/set?v=shared"),
            width_pt: 800.0,
            height_pt: 600.0,
            scale: 2.0,
            container_id: None,
        });
        assert_eq!(wait_title(&mut host, SlatId(3), "SET:"), "SET:shared");

        // 2. Read back across all three contexts + a second Shared slat sharing global profile.
        host.send(HostMsg::Navigate {
            slat_id: SlatId(1),
            url: format!("http://127.0.0.1:{port}/read"),
        });
        assert_eq!(
            wait_title(&mut host, SlatId(1), "READ:"),
            "READ:acct=work|work"
        );

        host.send(HostMsg::Navigate {
            slat_id: SlatId(2),
            url: format!("http://127.0.0.1:{port}/read"),
        });
        assert_eq!(
            wait_title(&mut host, SlatId(2), "READ:"),
            "READ:acct=personal|personal"
        );

        host.send(HostMsg::CreateSlat {
            slat_id: SlatId(4),
            url: format!("http://127.0.0.1:{port}/read"),
            width_pt: 800.0,
            height_pt: 600.0,
            scale: 2.0,
            container_id: None,
        });
        assert_eq!(
            wait_title(&mut host, SlatId(4), "READ:"),
            "READ:acct=shared|shared"
        );

        host.shutdown();
        stop_srv.store(true, Ordering::SeqCst);
        let _ = srv_thread.join();
    }

    #[test]
    #[ignore = "requires built Slat Engine.app bundle"]
    fn live_passkey_create_and_get_end_to_end() {
        use slat_ipc::{PasskeyAssertionPayload, PasskeyCreatedPayload, PasskeyReplyPayload};
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let engine_bin = locate_engine_binary()
            .expect("Slat Engine.app binary must exist for live passkey test");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();

        let initial_html =
            "<!doctype html><html><head><title>INITIAL</title></head><body>init</body></html>"
                .to_string();
        let html = "<!doctype html><html><body><script>\
            (async () => {\
              try {\
                const uv = await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable();\
                const cm = await PublicKeyCredential.isConditionalMediationAvailable();\
                const caps = await PublicKeyCredential.getClientCapabilities();\
                if (!uv || !cm || !caps.passkeyPlatformAuthenticator) {\
                  document.title = 'ERR:CAP:' + JSON.stringify({uv,cm,caps});\
                  return;\
                }\
                const enc = new TextEncoder();\
                const created = await navigator.credentials.create({\
                  publicKey: {\
                    rp: { id: 'localhost', name: 'Slat Test' },\
                    user: { id: enc.encode('user-1'), name: 'alice', displayName: 'Alice' },\
                    challenge: enc.encode('chal-create'),\
                    pubKeyCredParams: [{ type: 'public-key', alg: -7 }],\
                    attestation: 'direct',\
                    excludeCredentials: [{ type: 'public-key', id: enc.encode('existing-external-key') }],\
                    authenticatorSelection: { userVerification: 'required', authenticatorAttachment: 'platform' },\
                    extensions: { credProps: true, appidExclude: 'http://localhost', uvm: true, credentialProtectionPolicy: 'userVerificationOptional', enforceCredentialProtectionPolicy: false }\
                  }\
                });\
                if (!(created instanceof PublicKeyCredential) || created.id !== 'bW9jay1jcmVkLTE' || created.response.getPublicKeyAlgorithm() !== -7 || !created.toJSON().clientExtensionResults.credProps.rk) {\
                  document.title = 'ERR:CREATE:' + created?.id;\
                  return;\
                }\
                const asserted = await navigator.credentials.get({\
                  publicKey: {\
                    rpId: 'localhost',\
                    challenge: enc.encode('chal-get'),\
                    userVerification: 'preferred'\
                  }\
                });\
                if (!(asserted instanceof PublicKeyCredential) || asserted.id !== 'bW9jay1jcmVkLTE' || !asserted.response.signature) {\
                  document.title = 'ERR:GET:' + asserted?.id;\
                  return;\
                }\
                const ctrl = new AbortController();\
                const pendingAbort = navigator.credentials.get({\
                  signal: ctrl.signal,\
                  publicKey: { rpId: 'localhost', challenge: enc.encode('chal-abort') }\
                });\
                setTimeout(() => ctrl.abort(), 50);\
                try { await pendingAbort; document.title = 'ERR:NOABORT'; return; } catch (e) {}\
                document.title = 'PASS:WEBAUTHN';\
              } catch (err) {\
                document.title = 'ERR:EXC:' + (err && err.name) + ':' + (err && err.message);\
              }\
            })();\
            </script></body></html>".to_string();

        let stop_srv = Arc::new(AtomicBool::new(false));
        let stop_srv_clone = Arc::clone(&stop_srv);
        let initial_clone = initial_html.clone();
        let html_clone = html.clone();
        let srv_thread = std::thread::spawn(move || {
            while !stop_srv_clone.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = [0u8; 2048];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let body = if req.starts_with("GET /initial ") {
                            &initial_clone
                        } else {
                            &html_clone
                        };
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        let rt = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        );
        let tmp = TempDir::new().unwrap();
        let socket_path = tmp.path().join("passkey-test.sock");
        let profile_dir = tmp.path().join("profile");
        let filter_dir = tmp.path().join("filters");
        let _ = std::fs::create_dir_all(&profile_dir);
        let _ = std::fs::create_dir_all(&filter_dir);

        let spawner: EngineSpawner = Arc::new(move |sock, prof| {
            Command::new(&engine_bin)
                .arg("--socket")
                .arg(sock)
                .arg("--profile-dir")
                .arg(prof)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("spawn slat-engine: {e}"))
        });

        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            socket_path,
            profile_dir,
            filter_dir,
            spawner,
        )
        .expect("start RealEngineHost");

        let conn_deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !host.is_connected() && std::time::Instant::now() < conn_deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(host.is_connected(), "slat-engine failed to connect");

        host.send(HostMsg::CreateSlat {
            slat_id: SlatId(1),
            url: format!("http://127.0.0.1:{port}/initial"),
            width_pt: 800.0,
            height_pt: 600.0,
            scale: 2.0,
            container_id: None,
        });

        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let mut navigated_cross_origin = false;
        let mut cap_count = 0usize;
        let mut got_create = false;
        let mut got_get = false;
        let mut got_abort = false;
        let mut final_title = String::new();
        let mut seen_titles = Vec::new();

        while std::time::Instant::now() < deadline {
            for ev in host.drain_events() {
                match ev {
                    EngineMsg::PasskeyCapabilitiesRequested {
                        slat_id,
                        request_id,
                        origin,
                    } => {
                        cap_count += 1;
                        assert_eq!(origin, format!("http://localhost:{port}"));
                        host.send(HostMsg::PasskeyReply {
                            slat_id,
                            request_id,
                            reply: PasskeyReplyPayload::Capabilities { ready: true },
                        });
                    }
                    EngineMsg::PasskeyCreateRequested {
                        slat_id,
                        request_id,
                        origin,
                        rp_id,
                        user_name,
                        exclude,
                        user_verification,
                        attestation,
                        has_unsupported_extensions,
                        ..
                    } => {
                        assert_eq!(origin, format!("http://localhost:{port}"));
                        assert_eq!(rp_id.as_deref(), Some("localhost"));
                        assert_eq!(user_name, "alice");
                        assert_eq!(exclude.len(), 1);
                        assert_eq!(user_verification.as_deref(), Some("required"));
                        assert_eq!(attestation.as_deref(), Some("direct"));
                        assert!(!has_unsupported_extensions);
                        got_create = true;
                        host.send(HostMsg::PasskeyReply {
                            slat_id,
                            request_id,
                            reply: PasskeyReplyPayload::Created(PasskeyCreatedPayload {
                                credential_id: "bW9jay1jcmVkLTE".into(),
                                client_data_json: "eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIn0".into(),
                                attestation_object: "o2NmbXRkbm9uZQ".into(),
                                authenticator_data: "AQIDBA".into(),
                                public_key: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE".into(),
                            }),
                        });
                    }
                    EngineMsg::PasskeyGetRequested {
                        slat_id,
                        request_id,
                        origin,
                        challenge,
                        ..
                    } => {
                        assert_eq!(origin, format!("http://localhost:{port}"));
                        if !got_get {
                            got_get = true;
                            let _ = challenge;
                            host.send(HostMsg::PasskeyReply {
                                slat_id,
                                request_id,
                                reply: PasskeyReplyPayload::Assertion(PasskeyAssertionPayload {
                                    credential_id: "bW9jay1jcmVkLTE".into(),
                                    client_data_json: "eyJ0eXBlIjoid2ViYXV0aG4uZ2V0In0".into(),
                                    authenticator_data: "AQIDBA".into(),
                                    signature: "MEUCIQ".into(),
                                    user_handle: "dXNlci0x".into(),
                                }),
                            });
                        }
                    }
                    EngineMsg::PasskeyCancelled { .. } => {
                        got_abort = true;
                    }
                    EngineMsg::SlatMeta {
                        slat_id: SlatId(1),
                        title,
                        ..
                    } => {
                        if !title.is_empty() {
                            seen_titles.push(title.clone());
                        }
                        if title == "INITIAL" && !navigated_cross_origin {
                            navigated_cross_origin = true;
                            host.send(HostMsg::Navigate {
                                slat_id: SlatId(1),
                                url: format!("http://localhost:{port}/"),
                            });
                        }
                        if title.starts_with("PASS:") || title.starts_with("ERR:") {
                            final_title = title;
                        }
                    }
                    _ => {}
                }
            }
            if final_title.starts_with("ERR:") || (!final_title.is_empty() && got_abort) {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        host.shutdown();
        stop_srv.store(true, Ordering::SeqCst);
        let _ = srv_thread.join();

        assert!(
            got_create,
            "expected PasskeyCreateRequested from CEF page (cap_count={cap_count}, got_get={got_get}, got_abort={got_abort}, final_title={final_title:?}, seen_titles={seen_titles:?})"
        );
        assert!(
            got_get,
            "expected PasskeyGetRequested from CEF page (cap_count={cap_count}, final_title={final_title:?}, seen_titles={seen_titles:?})"
        );
        assert!(
            got_abort,
            "expected PasskeyCancelled after AbortController.abort() (final_title={final_title:?})"
        );
        assert_eq!(final_title, "PASS:WEBAUTHN");
    }

    #[test]
    #[ignore = "requires built Slat Engine.app bundle"]
    fn live_devtools_open_and_close_without_crash() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let engine_bin = locate_engine_binary()
            .expect("Slat Engine.app binary must exist for live devtools test");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();

        let stop_srv = Arc::new(AtomicBool::new(false));
        let stop_srv_clone = Arc::clone(&stop_srv);
        let srv_thread = std::thread::spawn(move || {
            while !stop_srv_clone.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = [0u8; 1024];
                        let _ = stream.read(&mut buf);
                        let html = "<!doctype html><html><head><title>DT</title></head><body><h1>hello</h1></body></html>";
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            html.len(),
                            html
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        let rt = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        );
        let tmp = TempDir::new().unwrap();
        let socket_path = tmp.path().join("devtools-test.sock");
        let profile_dir = tmp.path().join("profile");
        let filter_dir = tmp.path().join("filters");
        let _ = std::fs::create_dir_all(&profile_dir);
        let _ = std::fs::create_dir_all(&filter_dir);

        let spawner: EngineSpawner = Arc::new(move |sock, prof| {
            Command::new(&engine_bin)
                .arg("--socket")
                .arg(sock)
                .arg("--profile-dir")
                .arg(prof)
                .stdin(Stdio::null())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|e| format!("spawn slat-engine: {e}"))
        });

        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            socket_path,
            profile_dir,
            filter_dir,
            spawner,
        )
        .expect("start RealEngineHost");

        let conn_deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !host.is_connected() && std::time::Instant::now() < conn_deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(host.is_connected(), "slat-engine failed to connect");

        host.send(HostMsg::CreateSlat {
            slat_id: SlatId(1),
            url: format!("http://127.0.0.1:{port}/"),
            width_pt: 800.0,
            height_pt: 600.0,
            scale: 2.0,
            container_id: None,
        });

        let load_deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut loaded = false;
        while std::time::Instant::now() < load_deadline {
            for ev in host.drain_events() {
                if matches!(ev, EngineMsg::SlatCrashed { .. }) {
                    panic!("slat-engine crashed before opening DevTools");
                }
                if let EngineMsg::SlatMeta {
                    slat_id: SlatId(1),
                    title,
                    ..
                } = ev
                    && title == "DT"
                {
                    loaded = true;
                }
            }
            if loaded {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(loaded, "timed out waiting for DT page title");

        let dt_id = SlatId(2);
        let dt_surface = host.surface_for(dt_id);
        host.send(HostMsg::OpenDevTools {
            slat_id: SlatId(1),
            devtools_slat_id: dt_id,
            width_pt: 700.0,
            height_pt: 600.0,
            scale: 2.0,
            inspect_x: Some(40.0),
            inspect_y: Some(40.0),
        });
        let frame_deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut frame_size = None;
        let mut dt_urls: Vec<String> = Vec::new();
        let mut dt_titles: Vec<String> = Vec::new();
        while std::time::Instant::now() < frame_deadline {
            for ev in host.drain_events() {
                if let EngineMsg::SlatCrashed { slat_id } = ev {
                    panic!("slat-engine crashed opening DevTools for {slat_id:?}");
                }
                if let EngineMsg::SlatMeta {
                    slat_id,
                    url,
                    title,
                    ..
                } = ev
                    && slat_id == dt_id
                {
                    if !url.is_empty() && dt_urls.last().map(String::as_str) != Some(url.as_str()) {
                        dt_urls.push(url);
                    }
                    if !title.is_empty()
                        && dt_titles.last().map(String::as_str) != Some(title.as_str())
                    {
                        dt_titles.push(title);
                    }
                }
            }
            assert!(
                host.is_connected(),
                "slat-engine disconnected after OpenDevTools"
            );
            if let Some((_, [w, h])) = dt_surface.latest_transfer_and_display_size()
                && w > 0
                && h > 0
            {
                frame_size = Some([w, h]);
            }
            let has_frontend_url = dt_urls.iter().any(|u| {
                (u.contains("inspector.html") || u.contains("devtools_app.html"))
                    && u.contains("ws=127.0.0.1:")
            });
            let has_devtools_title = dt_titles.iter().any(|t| t.contains("DevTools"));
            if frame_size.is_some() && has_frontend_url && has_devtools_title {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        eprintln!(
            "live_devtools: revision={} size={frame_size:?} urls={dt_urls:?} titles={dt_titles:?}",
            dt_surface.revision()
        );
        assert!(
            frame_size.is_some(),
            "timed out waiting for non-empty DevTools IOSurface frame (revision={})",
            dt_surface.revision()
        );
        assert!(
            dt_urls.iter().any(|u| {
                (u.contains("inspector.html") || u.contains("devtools_app.html"))
                    && u.contains("ws=127.0.0.1:")
            }),
            "expected DevTools frontend URL, got {dt_urls:?}"
        );
        assert!(
            dt_titles.iter().any(|t| t.contains("DevTools")),
            "expected DevTools frontend title, got {dt_titles:?}"
        );

        host.send(HostMsg::CloseDevTools { slat_id: SlatId(1) });
        let close_until = std::time::Instant::now() + Duration::from_millis(500);
        while std::time::Instant::now() < close_until {
            for ev in host.drain_events() {
                if let EngineMsg::SlatCrashed { slat_id } = ev {
                    panic!("slat-engine crashed closing DevTools for {slat_id:?}");
                }
            }
            assert!(
                host.is_connected(),
                "slat-engine disconnected after CloseDevTools"
            );
            std::thread::sleep(Duration::from_millis(15));
        }

        host.shutdown();
        stop_srv.store(true, Ordering::SeqCst);
        let _ = srv_thread.join();
    }

    #[test]
    #[ignore = "requires built Slat Engine.app bundle"]
    fn live_download_link_and_redirect_saves_file() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let engine_bin = locate_engine_binary()
            .expect("Slat Engine.app binary must exist for live download test");
        let payload = b"SLAT-DMG-PAYLOAD-".repeat(2048);
        let payload_srv = payload.clone();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();

        let stop_srv = Arc::new(AtomicBool::new(false));
        let stop_srv_clone = Arc::clone(&stop_srv);
        let srv_thread = std::thread::spawn(move || {
            while !stop_srv_clone.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let path = req
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or("/");
                        if path == "/" {
                            let html = "<!doctype html><html><body style='margin:0'><a id='dl' href='/releases/download/v0.1.1/Slat-0.1.1-arm64.dmg' style='display:block;width:400px;height:400px'>Download</a></body></html>";
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                html.len(),
                                html
                            );
                            let _ = stream.write_all(resp.as_bytes());
                        } else if path.starts_with("/releases/download/") {
                            let resp = "HTTP/1.1 302 Found\r\nLocation: /cdn/Slat-0.1.1-arm64.dmg?X-Amz-Signature=test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                            let _ = stream.write_all(resp.as_bytes());
                        } else if path.starts_with("/cdn/") {
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"Slat-0.1.1-arm64.dmg\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                payload_srv.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(&payload_srv);
                        } else {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        let rt = Arc::new(
            Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap(),
        );
        let tmp = TempDir::new().unwrap();
        let socket_path = tmp.path().join("download-test.sock");
        let profile_dir = tmp.path().join("profile");
        let filter_dir = tmp.path().join("filters");
        let fake_home = tmp.path().join("home");
        let _ = std::fs::create_dir_all(&profile_dir);
        let _ = std::fs::create_dir_all(&filter_dir);
        let _ = std::fs::create_dir_all(&fake_home);
        let fake_home_env = fake_home.clone();

        let spawner: EngineSpawner = Arc::new(move |sock, prof| {
            Command::new(&engine_bin)
                .env("HOME", &fake_home_env)
                .arg("--socket")
                .arg(sock)
                .arg("--profile-dir")
                .arg(prof)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("spawn slat-engine: {e}"))
        });

        let mut host = RealEngineHost::start_with_config(
            Arc::clone(&rt),
            socket_path,
            profile_dir,
            filter_dir,
            spawner,
        )
        .expect("start RealEngineHost");

        let conn_deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !host.is_connected() && std::time::Instant::now() < conn_deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(host.is_connected(), "slat-engine failed to connect");

        let slat_id = SlatId(1);
        let page_url = format!("http://127.0.0.1:{port}/");
        host.send(HostMsg::CreateSlat {
            slat_id,
            url: page_url.clone(),
            width_pt: 800.0,
            height_pt: 600.0,
            scale: 1.0,
            container_id: None,
        });

        let load_deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut loaded = false;
        while std::time::Instant::now() < load_deadline {
            for ev in host.drain_events() {
                if let EngineMsg::SlatMeta {
                    slat_id: sid,
                    url,
                    is_loading,
                    ..
                } = ev
                    && sid == slat_id
                    && url == page_url
                    && !is_loading
                {
                    loaded = true;
                }
            }
            if loaded {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(loaded, "timed out waiting for test page {page_url} to load");

        let click_download_link = |host: &mut RealEngineHost| {
            let mods = Modifiers::default();
            host.send(HostMsg::PointerEvent {
                slat_id,
                kind: PointerEventKind::Move,
                x: 100.0,
                y: 100.0,
                button: None,
                click_count: 0,
                modifiers: mods,
            });
            host.send(HostMsg::PointerEvent {
                slat_id,
                kind: PointerEventKind::Down,
                x: 100.0,
                y: 100.0,
                button: Some(MouseButton::Left),
                click_count: 1,
                modifiers: mods,
            });
            host.send(HostMsg::PointerEvent {
                slat_id,
                kind: PointerEventKind::Up,
                x: 100.0,
                y: 100.0,
                button: Some(MouseButton::Left),
                click_count: 1,
                modifiers: mods,
            });
        };

        // First download: verify DownloadStarted, DownloadDone, original URL, and saved bytes.
        click_download_link(&mut host);

        let mut started: Option<(u64, String, String, Option<u64>)> = None;
        let mut done: Option<(u64, std::path::PathBuf, bool, Option<String>)> = None;
        let dl_deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < dl_deadline {
            for ev in host.drain_events() {
                match ev {
                    EngineMsg::DownloadStarted {
                        download_id,
                        url,
                        filename,
                        total_bytes,
                    } => {
                        started = Some((download_id, url, filename, total_bytes));
                    }
                    EngineMsg::DownloadDone {
                        download_id,
                        path,
                        success,
                        error,
                    } => {
                        done = Some((download_id, path, success, error));
                    }
                    _ => {}
                }
            }
            if started.is_some() && done.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        let (dl_id_1, url_1, filename_1, total_1) =
            started.expect("expected DownloadStarted event after clicking download link");
        assert_eq!(filename_1, "Slat-0.1.1-arm64.dmg");
        assert!(
            url_1.contains("/releases/download/v0.1.1/Slat-0.1.1-arm64.dmg"),
            "expected original pre-redirect URL, got {url_1}"
        );
        assert_eq!(total_1, Some(payload.len() as u64));

        let (done_id_1, done_path_1, success_1, err_1) =
            done.expect("expected DownloadDone event after clicking download link");
        assert_eq!(done_id_1, dl_id_1);
        assert!(success_1, "expected download success, got error={err_1:?}");
        assert_eq!(err_1, None);
        let expected_path_1 = fake_home.join("Downloads/Slat-0.1.1-arm64.dmg");
        assert_eq!(done_path_1, expected_path_1);
        assert_eq!(std::fs::read(&expected_path_1).unwrap(), payload);

        // Second download of the same file: verify collision deduplication preserves the first.
        click_download_link(&mut host);

        let mut started_2: Option<(u64, String)> = None;
        let mut done_2: Option<(u64, std::path::PathBuf, bool, Option<String>)> = None;
        let dl_deadline_2 = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < dl_deadline_2 {
            for ev in host.drain_events() {
                match ev {
                    EngineMsg::DownloadStarted {
                        download_id,
                        filename,
                        ..
                    } if download_id != dl_id_1 => {
                        started_2 = Some((download_id, filename));
                    }
                    EngineMsg::DownloadDone {
                        download_id,
                        path,
                        success,
                        error,
                    } if download_id != dl_id_1 => {
                        done_2 = Some((download_id, path, success, error));
                    }
                    _ => {}
                }
            }
            if started_2.is_some() && done_2.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        let (dl_id_2, filename_2) =
            started_2.expect("expected second DownloadStarted event after duplicate download");
        assert_eq!(filename_2, "Slat-0.1.1-arm64 (1).dmg");
        let (done_id_2, done_path_2, success_2, err_2) =
            done_2.expect("expected second DownloadDone event after duplicate download");
        assert_eq!(done_id_2, dl_id_2);
        assert!(
            success_2,
            "expected second download success, got error={err_2:?}"
        );
        assert_eq!(err_2, None);
        let expected_path_2 = fake_home.join("Downloads/Slat-0.1.1-arm64 (1).dmg");
        assert_eq!(done_path_2, expected_path_2);
        assert_eq!(std::fs::read(&expected_path_2).unwrap(), payload);
        assert_eq!(std::fs::read(&expected_path_1).unwrap(), payload);

        host.shutdown();
        stop_srv.store(true, Ordering::SeqCst);
        let _ = srv_thread.join();
    }
}
