//! Dedicated macOS CEF 158 OSR sidecar (`slat-engine`).

use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use cef::*;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{ClassType, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::{NSObjectProtocol, ns_string};
use slat_engine::bridge::{
    BridgeState, MsgSink, SlatDevToolsObserver, deliver_passkey_reply, eval_in_isolated_world,
    install_passkey_bridge, js_fill_credentials,
};
use slat_engine::frame_crop::SlatViewport;
use slat_engine::mach_tx::MachTransmitter;
use slat_engine::render::{
    RenderRegistry, SlatDisplayHandler, SlatDownloadHandler, SlatFindHandler, SlatRenderEntry,
    SlatRenderHandler,
};
use slat_engine::request::{
    RequestPolicyEngine, SlatLifeSpanHandler, SlatLoadHandler, SlatRequestHandler,
    SlatResourceRequestHandler,
};
use slat_ipc::protocol::{
    KeyEventKind, MouseButton, PROTOCOL_VERSION, PointerEventKind, ScrollEdge,
};
use slat_ipc::socket::{connect, default_socket_path};
use slat_ipc::{ContextMenuContext, EditCommand, EngineMsg, HostMsg, Modifiers, SlatId};
use slat_privacy::{
    AdBlocker, DISABLED_CHROMIUM_FEATURES, LOCK_CHROME_SERVICE_PREFS, PrefValue,
    THIRD_PARTY_COOKIE_PREFS, disable_features_switch_value,
};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

#[derive(Default)]
struct AppIvars {
    handling_send_event: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSApplication))]
    #[ivars = AppIvars]
    struct SlatNsApplication;

    unsafe impl NSObjectProtocol for SlatNsApplication {}

    unsafe impl CrAppProtocol for SlatNsApplication {
        #[unsafe(method(isHandlingSendEvent))]
        fn is_handling_send_event(&self) -> Bool {
            Bool::new(self.ivars().handling_send_event.get())
        }
    }

    unsafe impl CrAppControlProtocol for SlatNsApplication {
        #[unsafe(method(setHandlingSendEvent:))]
        fn set_handling_send_event(&self, handling_send_event: Bool) {
            self.ivars()
                .handling_send_event
                .set(handling_send_event.as_bool());
        }
    }

    unsafe impl CefAppProtocol for SlatNsApplication {}
);

#[allow(unsafe_code)]
fn init_ns_application() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: Running on the macOS main thread prior to `cef::initialize`; `SlatNsApplication`
    // subclasses `NSApplication` and implements `CefAppProtocol`.
    unsafe {
        let app: Retained<SlatNsApplication> =
            msg_send![SlatNsApplication::class(), sharedApplication];
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        let _ = mtm;
        let _ = ns_string!("slat-engine");
    }
}

#[derive(Clone)]
struct DevToolsClientHandlers {
    render_handler: RenderHandler,
    life_span_handler: LifeSpanHandler,
    display_handler: DisplayHandler,
}

wrap_client! {
    struct DevToolsClient {
        handlers: DevToolsClientHandlers,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.handlers.render_handler.clone())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.handlers.life_span_handler.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.handlers.display_handler.clone())
        }
    }
}

wrap_browser_process_handler! {
    struct SlatBrowserProcessHandler {
        prefs_applied: Arc<Mutex<bool>>,
        policy: Arc<Mutex<RequestPolicyEngine>>,
        farble_seed: String,
        widevine_cdm_path: Option<PathBuf>,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            apply_locked_request_context_prefs();
            if let Ok(mut applied) = self.prefs_applied.lock() {
                *applied = true;
            }
        }

        fn on_before_child_process_launch(&self, command_line: Option<&mut CommandLine>) {
            let Some(cmd) = command_line else {
                return;
            };
            cmd.append_switch_with_value(
                Some(&CefString::from("slat-farble-seed")),
                Some(&CefString::from(self.farble_seed.as_str())),
            );
            let csv = self
                .policy
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .disabled_shield_hosts_csv();
            if !csv.is_empty() {
                cmd.append_switch_with_value(
                    Some(&CefString::from("slat-farble-disabled-hosts")),
                    Some(&CefString::from(csv.as_str())),
                );
            }
            if let Some(ref wv_path) = self.widevine_cdm_path
                && wv_path.exists()
            {
                cmd.append_switch_with_value(
                    Some(&CefString::from("slat-widevine-cdm-path")),
                    Some(&CefString::from(wv_path.to_string_lossy().as_ref())),
                );
            }
        }
    }
}

wrap_app! {
    struct SlatCefApp {
        prefs_applied: Arc<Mutex<bool>>,
        policy: Arc<Mutex<RequestPolicyEngine>>,
        farble_seed: String,
        widevine_cdm_path: Option<PathBuf>,
        debug_port: u16,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let Some(cmd) = command_line else {
                return;
            };
            let disabled = disable_features_switch_value();
            cmd.append_switch_with_value(
                Some(&CefString::from("disable-features")),
                Some(&CefString::from(disabled.as_str())),
            );
            cmd.append_switch_with_value(
                Some(&CefString::from("force-webrtc-ip-handling-policy")),
                Some(&CefString::from("disable_non_proxied_udp")),
            );
            cmd.append_switch(Some(&CefString::from("disable-background-networking")));
            cmd.append_switch(Some(&CefString::from("disable-component-update")));
            cmd.append_switch(Some(&CefString::from("no-first-run")));
            cmd.append_switch(Some(&CefString::from("use-mock-keychain")));
            if self.debug_port != 0 {
                let origins = format!(
                    "http://127.0.0.1:{},devtools://devtools,https://chrome-devtools-frontend.appspot.com",
                    self.debug_port
                );
                cmd.append_switch_with_value(
                    Some(&CefString::from("remote-allow-origins")),
                    Some(&CefString::from(origins.as_str())),
                );
            }
            if let Some(ref wv_path) = self.widevine_cdm_path
                && wv_path.exists()
            {
                cmd.append_switch_with_value(
                    Some(&CefString::from("slat-widevine-cdm-path")),
                    Some(&CefString::from(wv_path.to_string_lossy().as_ref())),
                );
            }
            let _ = DISABLED_CHROMIUM_FEATURES.len();
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(SlatBrowserProcessHandler::new(
                Arc::clone(&self.prefs_applied),
                Arc::clone(&self.policy),
                self.farble_seed.clone(),
                self.widevine_cdm_path.clone(),
            ))
        }
    }
}

wrap_request_context_handler! {
    struct SlatRequestContextHandler {}

    impl RequestContextHandler {
        fn on_request_context_initialized(&self, request_context: Option<&mut RequestContext>) {
            if let Some(ctx) = request_context {
                apply_locked_prefs_to_context(ctx);
            }
        }
    }
}

wrap_context_menu_handler! {
    struct SlatContextMenuHandler {
        slat_id: SlatId,
        emit: MsgSink,
    }

    impl ContextMenuHandler {
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
        ) {
            if let Some(m) = model {
                let _ = m.clear();
            }
        }

        fn run_context_menu(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            _model: Option<&mut MenuModel>,
            callback: Option<&mut RunContextMenuCallback>,
        ) -> i32 {
            if let Some(cb) = callback {
                cb.cancel();
            }
            let opt_str = |s: CefStringUserfree| {
                let converted = CefString::from(&s).to_string();
                (!converted.is_empty()).then_some(converted)
            };
            let (can_go_back, can_go_forward) = browser
                .map(|b| (b.can_go_back() != 0, b.can_go_forward() != 0))
                .unwrap_or((false, false));
            let ctx = if let Some(p) = params {
                ContextMenuContext {
                    slat_id: self.slat_id,
                    x: p.xcoord() as f32,
                    y: p.ycoord() as f32,
                    link_url: opt_str(p.link_url()),
                    src_url: opt_str(p.source_url()),
                    has_image: p.has_image_contents() != 0,
                    selection_text: opt_str(p.selection_text()),
                    is_editable: p.is_editable() != 0,
                    page_url: opt_str(p.page_url()),
                    frame_url: opt_str(p.frame_url()),
                    can_go_back,
                    can_go_forward,
                }
            } else {
                ContextMenuContext {
                    slat_id: self.slat_id,
                    x: 0.0,
                    y: 0.0,
                    link_url: None,
                    src_url: None,
                    has_image: false,
                    selection_text: None,
                    is_editable: false,
                    page_url: None,
                    frame_url: None,
                    can_go_back,
                    can_go_forward,
                }
            };
            (self.emit)(EngineMsg::ContextMenuRequested(ctx));
            1
        }
    }
}

#[derive(Clone)]
struct SlatClientHandlers {
    render_handler: RenderHandler,
    request_handler: RequestHandler,
    life_span_handler: LifeSpanHandler,
    load_handler: LoadHandler,
    display_handler: DisplayHandler,
    find_handler: FindHandler,
    download_handler: DownloadHandler,
    context_menu_handler: ContextMenuHandler,
}

wrap_client! {
    struct SlatClient {
        handlers: SlatClientHandlers,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.handlers.render_handler.clone())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.handlers.request_handler.clone())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.handlers.life_span_handler.clone())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.handlers.load_handler.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.handlers.display_handler.clone())
        }

        fn find_handler(&self) -> Option<FindHandler> {
            Some(self.handlers.find_handler.clone())
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(self.handlers.download_handler.clone())
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(self.handlers.context_menu_handler.clone())
        }
    }
}

fn apply_pref_entry(ctx: &RequestContext, name: &str, value: PrefValue) {
    let pref_name = CefString::from(name);
    if ctx.has_preference(Some(&pref_name)) == 0 || ctx.can_set_preference(Some(&pref_name)) == 0 {
        return;
    }
    let Some(mut cef_val) = value_create() else {
        return;
    };
    match value {
        PrefValue::Bool(b) => {
            let _ = cef_val.set_bool(i32::from(b));
        }
        PrefValue::Int(i) => {
            let _ = cef_val.set_int(i);
        }
        PrefValue::String(s) => {
            let cef_s = CefString::from(s);
            let _ = cef_val.set_string(Some(&cef_s));
        }
    }
    let mut error = CefString::from("");
    let ok = ctx.set_preference(Some(&pref_name), Some(&mut cef_val), Some(&mut error));
    if ok == 0 {
        eprintln!("slat-engine: failed setting pref {name}: {error}");
        return;
    }

    // Read-back verification.
    if let Some(readback) = ctx.preference(Some(&pref_name)) {
        let matched = match value {
            PrefValue::Bool(b) => (readback.bool() != 0) == b,
            PrefValue::Int(i) => readback.int() == i,
            PrefValue::String(s) => CefString::from(&readback.string()).to_string() == s,
        };
        if !matched {
            eprintln!("slat-engine: preference readback mismatch for {name}");
        }
    }
}

fn apply_locked_prefs_to_context(ctx: &RequestContext) {
    for &(name, val) in LOCK_CHROME_SERVICE_PREFS
        .iter()
        .chain(THIRD_PARTY_COOKIE_PREFS.iter())
    {
        apply_pref_entry(ctx, name, val);
    }
}

fn apply_locked_request_context_prefs() {
    let Some(ctx) = request_context_get_global_context() else {
        return;
    };
    apply_locked_prefs_to_context(&ctx);
}

fn default_profile_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support/slat/profile"))
        .unwrap_or_else(|| std::env::temp_dir().join("slat-profile"))
}

fn parse_cli_args() -> (PathBuf, PathBuf, Option<PathBuf>) {
    let mut socket_path = None;
    let mut profile_dir = None;
    let mut widevine_cdm_path = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => socket_path = args.next().map(PathBuf::from),
            "--profile-dir" => profile_dir = args.next().map(PathBuf::from),
            "--widevine-cdm-path" => widevine_cdm_path = args.next().map(PathBuf::from),
            _ => {}
        }
    }
    let sock = socket_path
        .or_else(|| default_socket_path(std::process::id()))
        .unwrap_or_else(|| std::env::temp_dir().join("slat-engine.sock"));
    let prof = profile_dir.unwrap_or_else(default_profile_dir);
    (sock, prof, widevine_cdm_path)
}

fn cef_modifiers(mods: Modifiers) -> u32 {
    let mut flags = 0_u32;
    if mods.shift {
        flags |= 1 << 1;
    }
    if mods.ctrl {
        flags |= 1 << 2;
    }
    if mods.opt {
        flags |= 1 << 3;
    }
    if mods.cmd {
        flags |= 1 << 7;
    }
    flags
}

struct EngineRuntime {
    browsers: Arc<Mutex<HashMap<SlatId, Browser>>>,
    devtools_for_target: HashMap<SlatId, SlatId>,
    observers: Arc<Mutex<HashMap<SlatId, Registration>>>,
    registry: Arc<Mutex<RenderRegistry>>,
    policy: Arc<Mutex<RequestPolicyEngine>>,
    bridge_state: Arc<Mutex<BridgeState>>,
    canceled_downloads: Arc<Mutex<HashSet<u64>>>,
    finished_downloads: Arc<Mutex<HashSet<u64>>>,
    profile_dir: PathBuf,
    container_contexts: HashMap<String, RequestContext>,
    filter_dir: PathBuf,
    debug_port: u16,
    host_tx: mpsc::Sender<HostMsg>,
    emit: MsgSink,
}

impl EngineRuntime {
    fn handle_host_msg(&mut self, msg: HostMsg) -> bool {
        match msg {
            HostMsg::Hello {
                mach_service,
                profile_dir: _,
                filter_dir,
                widevine_cdm_path: _,
            } => {
                self.filter_dir = filter_dir.clone();
                {
                    let mut p = self.policy.lock().unwrap_or_else(|e| e.into_inner());
                    p.reload_filters(&filter_dir);
                }
                match MachTransmitter::connect(&mach_service) {
                    Ok(tx) => {
                        let mut reg = self.registry.lock().unwrap_or_else(|e| e.into_inner());
                        reg.mach_tx = Some(Arc::new(tx));
                    }
                    Err(err) => {
                        eprintln!(
                            "slat-engine: failed MachSurfaceSender::connect({mach_service}): {err}"
                        );
                    }
                }
                (self.emit)(EngineMsg::Ready {
                    version: PROTOCOL_VERSION,
                });
            }
            HostMsg::CreateSlat {
                slat_id,
                url,
                width_pt,
                height_pt,
                scale,
                container_id,
            } => {
                self.create_slat(slat_id, &url, width_pt, height_pt, scale, container_id);
            }
            HostMsg::CloseSlat { slat_id } => {
                if let Some(dt_id) = self.devtools_for_target.remove(&slat_id) {
                    if let Some(dt_browser) = self
                        .browsers
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&dt_id)
                        && let Some(dt_host) = dt_browser.host()
                    {
                        dt_host.close_browser(1);
                    }
                    self.registry
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .slats
                        .remove(&dt_id);
                }
                if let Some(target_id) = self
                    .devtools_for_target
                    .iter()
                    .find_map(|(k, v)| (*v == slat_id).then_some(*k))
                {
                    self.devtools_for_target.remove(&target_id);
                }
                if let Some(browser) = self
                    .browsers
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&slat_id)
                    && let Some(host) = browser.host()
                {
                    host.close_browser(1);
                }
                self.observers
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&slat_id);
                self.registry
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .slats
                    .remove(&slat_id);
                self.policy
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove_slat(slat_id);
                self.bridge_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove_slat(slat_id);
            }
            HostMsg::Navigate { slat_id, url } => {
                let updated = self
                    .bridge_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .update_pending_navigation_if_waiting(slat_id, &url);
                if !updated && let Some(frame) = self.browser(slat_id).and_then(|b| b.main_frame())
                {
                    let target = CefString::from(url.as_str());
                    frame.load_url(Some(&target));
                }
            }
            HostMsg::GoBack { slat_id } => {
                if let Some(b) = self.browser(slat_id)
                    && b.can_go_back() != 0
                {
                    b.go_back();
                }
            }
            HostMsg::GoForward { slat_id } => {
                if let Some(b) = self.browser(slat_id)
                    && b.can_go_forward() != 0
                {
                    b.go_forward();
                }
            }
            HostMsg::Reload { slat_id } => {
                if let Some(b) = self.browser(slat_id) {
                    b.reload();
                }
            }
            HostMsg::Stop { slat_id } => {
                if let Some(b) = self.browser(slat_id) {
                    b.stop_load();
                }
            }
            HostMsg::SetVisibility {
                slat_id,
                visible,
                width_pt,
                height_pt,
                scale,
            } => {
                let mut size_changed = false;
                {
                    let mut reg = self.registry.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(entry) = reg.slats.get_mut(&slat_id) {
                        size_changed = entry.viewport.apply_resize(width_pt, height_pt, scale);
                        entry.visible = visible;
                    }
                }
                if let Some(host) = self.browser(slat_id).and_then(|b| b.host()) {
                    host.was_hidden(i32::from(!visible));
                    if size_changed && visible {
                        host.was_resized();
                    }
                }
            }
            HostMsg::PointerEvent {
                slat_id,
                kind,
                x,
                y,
                button,
                click_count,
                modifiers,
            } => {
                if let Some(host) = self.browser(slat_id).and_then(|b| b.host()) {
                    let mut event_mods = cef_modifiers(modifiers);
                    if let Some(b) = button {
                        event_mods |= match b {
                            MouseButton::Left => 1 << 4,
                            MouseButton::Middle => 1 << 5,
                            MouseButton::Right => 1 << 6,
                        };
                    }
                    let event = MouseEvent {
                        x: x.round() as i32,
                        y: y.round() as i32,
                        modifiers: event_mods,
                    };
                    let btn = match button.unwrap_or(MouseButton::Left) {
                        MouseButton::Left => MouseButtonType::LEFT,
                        MouseButton::Middle => MouseButtonType::MIDDLE,
                        MouseButton::Right => MouseButtonType::RIGHT,
                    };
                    match kind {
                        PointerEventKind::Move => host.send_mouse_move_event(Some(&event), 0),
                        PointerEventKind::Leave => host.send_mouse_move_event(Some(&event), 1),
                        PointerEventKind::Down => {
                            host.set_focus(1);
                            host.send_mouse_click_event(
                                Some(&event),
                                btn,
                                0,
                                click_count.max(1) as i32,
                            );
                        }
                        PointerEventKind::Up => host.send_mouse_click_event(
                            Some(&event),
                            btn,
                            1,
                            click_count.max(1) as i32,
                        ),
                    }
                }
            }
            HostMsg::WheelEvent {
                slat_id,
                x,
                y,
                delta_x,
                delta_y,
                modifiers,
            } => {
                if let Some(host) = self.browser(slat_id).and_then(|b| b.host()) {
                    let event = MouseEvent {
                        x: x.round() as i32,
                        y: y.round() as i32,
                        modifiers: cef_modifiers(modifiers),
                    };
                    host.send_mouse_wheel_event(
                        Some(&event),
                        delta_x.round() as i32,
                        delta_y.round() as i32,
                    );
                }
            }
            HostMsg::KeyEvent {
                slat_id,
                kind,
                key,
                text,
                key_code,
                native_key_code,
                modifiers,
                is_repeat,
            } => {
                if matches!(kind, KeyEventKind::KeyDown | KeyEventKind::RawKeyDown)
                    && modifiers.cmd
                    && !modifiers.ctrl
                    && !modifiers.opt
                    && let Some(browser) = self.browser(slat_id)
                    && let Some(frame) = browser.focused_frame().or_else(|| browser.main_frame())
                {
                    let lower = key.to_ascii_lowercase();
                    match (lower.as_str(), modifiers.shift) {
                        ("a", false) => {
                            frame.select_all();
                            return true;
                        }
                        ("c", false) => {
                            frame.copy();
                            return true;
                        }
                        ("v", false) => {
                            frame.paste();
                            return true;
                        }
                        ("x", false) => {
                            frame.cut();
                            return true;
                        }
                        ("z", false) => {
                            frame.undo();
                            return true;
                        }
                        ("z", true) => {
                            frame.redo();
                            return true;
                        }
                        _ => {}
                    }
                }
                if let Some(host) = self.browser(slat_id).and_then(|b| b.host()) {
                    let ch = text
                        .as_deref()
                        .and_then(|t| t.encode_utf16().next())
                        .unwrap_or(0);
                    let mut cef_mods = cef_modifiers(modifiers);
                    if is_repeat {
                        cef_mods |= 1 << 13;
                    }
                    let make_ev = |event_type, wk_code, c_unit| KeyEvent {
                        size: std::mem::size_of::<KeyEvent>(),
                        type_: event_type,
                        modifiers: cef_mods,
                        windows_key_code: wk_code,
                        native_key_code: native_key_code as i32,
                        is_system_key: 0,
                        character: c_unit,
                        unmodified_character: c_unit,
                        focus_on_editable_field: 0,
                    };

                    match kind {
                        KeyEventKind::KeyDown | KeyEventKind::RawKeyDown => {
                            let down = make_ev(KeyEventType::RAWKEYDOWN, key_code as i32, ch);
                            host.send_key_event(Some(&down));
                            if !modifiers.cmd
                                && !modifiers.ctrl
                                && let Some(ref txt) = text
                            {
                                for unit in txt.encode_utf16() {
                                    let wk = if unit == b'\r' as u16 {
                                        key_code as i32
                                    } else {
                                        unit as i32
                                    };
                                    let char_ev = make_ev(KeyEventType::CHAR, wk, unit);
                                    host.send_key_event(Some(&char_ev));
                                }
                            }
                            let up = make_ev(KeyEventType::KEYUP, key_code as i32, ch);
                            host.send_key_event(Some(&up));
                        }
                        KeyEventKind::Char => {
                            let ev = make_ev(KeyEventType::CHAR, key_code as i32, ch);
                            host.send_key_event(Some(&ev));
                        }
                        KeyEventKind::KeyUp => {
                            let ev = make_ev(KeyEventType::KEYUP, key_code as i32, ch);
                            host.send_key_event(Some(&ev));
                        }
                    }
                }
            }
            HostMsg::FocusSlat { slat_id, focused } => {
                if let Some(host) = self.browser(slat_id).and_then(|b| b.host()) {
                    host.set_focus(i32::from(focused));
                }
            }
            HostMsg::SetZoom {
                slat_id,
                zoom_level,
            } => {
                if let Some(host) = self.browser(slat_id).and_then(|b| b.host()) {
                    host.set_zoom_level(zoom_level);
                }
            }
            HostMsg::SetSiteShield { host, enabled } => {
                let csv = {
                    let mut p = self.policy.lock().unwrap_or_else(|e| e.into_inner());
                    p.set_site_shield(&host, enabled);
                    p.disabled_shield_hosts_csv()
                };
                let target_host = host.trim().to_ascii_lowercase();
                let snapshot: Vec<Browser> = {
                    self.browsers
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .values()
                        .cloned()
                        .collect()
                };
                for browser in snapshot {
                    if let Some(frame) = browser.main_frame() {
                        if let Some(mut msg) = process_message_create(Some(&CefString::from(
                            "slat.farble_disabled_hosts",
                        ))) {
                            if let Some(args) = msg.argument_list() {
                                let _ = args.set_string(0, Some(&CefString::from(csv.as_str())));
                            }
                            frame.send_process_message(ProcessId::RENDERER, Some(&mut msg));
                        }
                        let frame_url = CefString::from(&frame.url()).to_string();
                        if url_matches_host(&frame_url, &target_host) {
                            browser.reload_ignore_cache();
                        }
                    }
                }
            }
            HostMsg::ReloadFilters => {
                let filter_dir = self.filter_dir.clone();
                let mut p = self.policy.lock().unwrap_or_else(|e| e.into_inner());
                p.reload_filters(&filter_dir);
            }
            HostMsg::ScrollBy { slat_id, dx, dy } => {
                if let Some(browser) = self.browser(slat_id) {
                    let js = format!("window.scrollBy({dx}, {dy});");
                    let _ =
                        eval_in_isolated_world(&browser, slat_id, None, &js, &self.bridge_state);
                }
            }
            HostMsg::ScrollTo { slat_id, edge } => {
                if let Some(browser) = self.browser(slat_id) {
                    let js = match edge {
                        ScrollEdge::Top => "window.scrollTo(0, 0);",
                        ScrollEdge::Bottom => {
                            "window.scrollTo(0, document.documentElement.scrollHeight);"
                        }
                    };
                    let _ = eval_in_isolated_world(&browser, slat_id, None, js, &self.bridge_state);
                }
            }
            HostMsg::BlurActiveInput { slat_id } => {
                if let Some(browser) = self.browser(slat_id) {
                    let js =
                        "globalThis.__slatBridge && globalThis.__slatBridge.blurActiveInput();";
                    let _ = eval_in_isolated_world(&browser, slat_id, None, js, &self.bridge_state);
                }
            }
            HostMsg::ScanHints { slat_id } => {
                if let Some(browser) = self.browser(slat_id) {
                    let js = "globalThis.__slatBridge && globalThis.__slatBridge.scanHints();";
                    let _ = eval_in_isolated_world(&browser, slat_id, None, js, &self.bridge_state);
                }
            }
            HostMsg::ActivateHint {
                slat_id,
                target_id,
                new_slat,
            } => {
                if let Some(browser) = self.browser(slat_id) {
                    let js = format!(
                        "globalThis.__slatBridge && globalThis.__slatBridge.activateHint({target_id}, {new_slat});"
                    );
                    let _ =
                        eval_in_isolated_world(&browser, slat_id, None, &js, &self.bridge_state);
                }
            }
            HostMsg::Find {
                slat_id,
                query,
                forward,
                match_case,
            } => {
                if let Some(host) = self.browser(slat_id).and_then(|b| b.host()) {
                    let q = CefString::from(query.as_str());
                    host.find(Some(&q), i32::from(forward), i32::from(match_case), 1);
                }
            }
            HostMsg::StopFind { slat_id } => {
                if let Some(host) = self.browser(slat_id).and_then(|b| b.host()) {
                    host.stop_finding(1);
                }
            }
            HostMsg::FillCredentials {
                slat_id,
                frame_id,
                username,
                password,
                otp,
            } => {
                if let Some(browser) = self.browser(slat_id) {
                    let js = js_fill_credentials(&username, &password, otp.as_deref());
                    let fid = (!frame_id.is_empty()).then_some(frame_id.as_str());
                    let _ = eval_in_isolated_world(&browser, slat_id, fid, &js, &self.bridge_state);
                }
            }
            HostMsg::PasskeyReply {
                slat_id,
                request_id,
                reply,
            } => {
                if let Some(browser) = self.browser(slat_id) {
                    let _ = deliver_passkey_reply(
                        &browser,
                        slat_id,
                        request_id,
                        &reply,
                        &self.bridge_state,
                    );
                }
            }
            HostMsg::EditAction { slat_id, command } => {
                if let Some(browser) = self.browser(slat_id)
                    && let Some(frame) = browser.focused_frame().or_else(|| browser.main_frame())
                {
                    match command {
                        EditCommand::Copy => frame.copy(),
                        EditCommand::Cut => frame.cut(),
                        EditCommand::Paste => frame.paste(),
                        EditCommand::SelectAll => frame.select_all(),
                    }
                }
            }
            HostMsg::CancelDownload { download_id } => {
                self.canceled_downloads
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(download_id);
            }
            HostMsg::OpenDevTools {
                slat_id,
                devtools_slat_id,
                width_pt,
                height_pt,
                scale,
                inspect_x: _,
                inspect_y: _,
            } => {
                if self.debug_port == 0 {
                    return true;
                }
                {
                    let mut reg = self.registry.lock().unwrap_or_else(|e| e.into_inner());
                    reg.slats.insert(
                        devtools_slat_id,
                        SlatRenderEntry {
                            viewport: SlatViewport::new(width_pt, height_pt, scale),
                            visible: true,
                        },
                    );
                }
                self.devtools_for_target.insert(slat_id, devtools_slat_id);

                if let Some(existing) = self.browser(devtools_slat_id) {
                    if let Some(dt_host) = existing.host() {
                        dt_host.was_resized();
                        dt_host.set_focus(1);
                    }
                    return true;
                }

                let target_url = self
                    .browser(slat_id)
                    .and_then(|b| b.main_frame())
                    .map(|f| CefString::from(&f.url()).to_string())
                    .unwrap_or_default();

                let browsers_ref = Arc::clone(&self.browsers);
                let on_created: slat_engine::request::BrowserCreatedCallback =
                    Arc::new(move |dt_sid, dt_browser| {
                        if let Some(dt_host) = dt_browser.host() {
                            dt_host.was_resized();
                            dt_host.set_focus(1);
                        }
                        browsers_ref
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(dt_sid, dt_browser);
                    });

                let mut dt_client = DevToolsClient::new(DevToolsClientHandlers {
                    render_handler: SlatRenderHandler::new(
                        devtools_slat_id,
                        Arc::clone(&self.registry),
                        Arc::clone(&self.emit),
                    ),
                    life_span_handler: SlatLifeSpanHandler::new(
                        devtools_slat_id,
                        Arc::clone(&self.emit),
                        on_created,
                    ),
                    display_handler: SlatDisplayHandler::new(
                        devtools_slat_id,
                        Arc::clone(&self.emit),
                    ),
                });

                let mut window_info = WindowInfo::default().set_as_windowless(std::ptr::null_mut());
                window_info.shared_texture_enabled = 1;
                let settings = BrowserSettings {
                    size: std::mem::size_of::<BrowserSettings>(),
                    windowless_frame_rate: 120,
                    ..Default::default()
                };
                let cef_url = CefString::from("about:blank");
                if let Some(dt_browser) = browser_host_create_browser_sync(
                    Some(&window_info),
                    Some(&mut dt_client),
                    Some(&cef_url),
                    Some(&settings),
                    None,
                    None,
                ) {
                    if let Some(dt_host) = dt_browser.host() {
                        dt_host.was_resized();
                        dt_host.set_focus(1);
                    }
                    self.browsers
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(devtools_slat_id, dt_browser);
                }

                // Resolve /json/list off the CEF UI thread so Chromium's UI loop can answer
                // the HTTP request without self-deadlocking, then Navigate the DevTools Slat.
                let port = self.debug_port;
                let host_tx = self.host_tx.clone();
                std::thread::spawn(move || {
                    for attempt in 0..8 {
                        if let Some(url) = fetch_devtools_frontend_url(port, &target_url) {
                            let _ = host_tx.send(HostMsg::Navigate {
                                slat_id: devtools_slat_id,
                                url,
                            });
                            return;
                        }
                        if attempt < 7 {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                    }
                    eprintln!(
                        "slat-engine: timed out resolving DevTools frontend URL on 127.0.0.1:{port}"
                    );
                });
            }
            HostMsg::CloseDevTools { slat_id } => {
                if let Some(dt_id) = self.devtools_for_target.remove(&slat_id) {
                    if let Some(dt_browser) = self
                        .browsers
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&dt_id)
                        && let Some(dt_host) = dt_browser.host()
                    {
                        dt_host.close_browser(1);
                    }
                    self.registry
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .slats
                        .remove(&dt_id);
                }
            }
            HostMsg::Shutdown => {
                return false;
            }
        }
        true
    }

    fn browser(&self, slat_id: SlatId) -> Option<Browser> {
        self.browsers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&slat_id)
            .cloned()
    }

    fn request_context_for_container(
        &mut self,
        container_id: Option<&str>,
    ) -> Option<RequestContext> {
        let normalized = container_id.and_then(slat_core::SpaceContainer::normalize_id)?;
        if let Some(existing) = self.container_contexts.get(&normalized) {
            return Some(existing.clone());
        }
        let container_dir = self.profile_dir.join("containers").join(&normalized);
        let _ = std::fs::create_dir_all(&container_dir);
        let canonical = container_dir.canonicalize().unwrap_or(container_dir);
        let settings = RequestContextSettings {
            size: std::mem::size_of::<RequestContextSettings>(),
            cache_path: CefString::from(canonical.to_string_lossy().as_ref()),
            persist_session_cookies: 1,
            ..Default::default()
        };
        let mut handler = SlatRequestContextHandler::new();
        let ctx = request_context_create_context(Some(&settings), Some(&mut handler))?;
        apply_locked_prefs_to_context(&ctx);
        self.container_contexts.insert(normalized, ctx.clone());
        Some(ctx)
    }

    fn create_slat(
        &mut self,
        slat_id: SlatId,
        url: &str,
        width_pt: f32,
        height_pt: f32,
        scale: f32,
        container_id: Option<String>,
    ) {
        {
            let mut reg = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            reg.slats.insert(
                slat_id,
                SlatRenderEntry {
                    viewport: SlatViewport::new(width_pt, height_pt, scale),
                    visible: true,
                },
            );
        }

        let browsers_ref = Arc::clone(&self.browsers);
        let observers_ref = Arc::clone(&self.observers);
        let bridge_ref = Arc::clone(&self.bridge_state);
        let emit_ref = Arc::clone(&self.emit);

        let on_created: slat_engine::request::BrowserCreatedCallback = {
            let browsers_ref = Arc::clone(&browsers_ref);
            let observers_ref = Arc::clone(&observers_ref);
            let bridge_ref = Arc::clone(&bridge_ref);
            let emit_ref = Arc::clone(&emit_ref);
            Arc::new(move |sid, browser| {
                if let Some(host) = browser.host() {
                    let mut obs_guard = observers_ref.lock().unwrap_or_else(|e| e.into_inner());
                    if let std::collections::hash_map::Entry::Vacant(e) = obs_guard.entry(sid) {
                        let mut observer = SlatDevToolsObserver::new(
                            sid,
                            Arc::clone(&bridge_ref),
                            Arc::clone(&emit_ref),
                        );
                        if let Some(reg) = host.add_dev_tools_message_observer(Some(&mut observer))
                        {
                            e.insert(reg);
                        }
                    }
                    drop(obs_guard);
                    install_passkey_bridge(&browser, sid, &bridge_ref);
                }
                browsers_ref
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(sid, browser);
            })
        };

        let mut client = SlatClient::new(SlatClientHandlers {
            render_handler: SlatRenderHandler::new(
                slat_id,
                Arc::clone(&self.registry),
                Arc::clone(&self.emit),
            ),
            request_handler: SlatRequestHandler::new(
                slat_id,
                Arc::clone(&self.policy),
                Arc::clone(&self.emit),
                SlatResourceRequestHandler::new(
                    slat_id,
                    Arc::clone(&self.policy),
                    Arc::clone(&self.emit),
                ),
            ),
            life_span_handler: SlatLifeSpanHandler::new(
                slat_id,
                Arc::clone(&self.emit),
                on_created,
            ),
            load_handler: SlatLoadHandler::new(
                slat_id,
                Arc::clone(&self.policy),
                Arc::clone(&self.bridge_state),
                Arc::clone(&self.emit),
            ),
            display_handler: SlatDisplayHandler::new(slat_id, Arc::clone(&self.emit)),
            find_handler: SlatFindHandler::new(slat_id, Arc::clone(&self.emit)),
            download_handler: SlatDownloadHandler::new(
                Arc::clone(&self.emit),
                Arc::clone(&self.canceled_downloads),
                Arc::clone(&self.finished_downloads),
            ),
            context_menu_handler: SlatContextMenuHandler::new(slat_id, Arc::clone(&self.emit)),
        });

        let mut window_info = WindowInfo::default().set_as_windowless(std::ptr::null_mut());
        window_info.shared_texture_enabled = 1;
        let browser_settings = BrowserSettings {
            size: std::mem::size_of::<BrowserSettings>(),
            windowless_frame_rate: 120,
            ..Default::default()
        };
        // Defer initial URL load until CDP passkey hooks acknowledge registration so
        // document_start WebAuthn shims are armed before the first script executes.
        {
            let mut guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
            guard.queue_initial_navigation_before_ack(slat_id, url.to_string());
        }
        let cef_url = CefString::from("about:blank");
        let mut req_ctx = self.request_context_for_container(container_id.as_deref());

        if let Some(browser) = browser_host_create_browser_sync(
            Some(&window_info),
            Some(&mut client),
            Some(&cef_url),
            Some(&browser_settings),
            None,
            req_ctx.as_mut(),
        ) {
            if let Some(host) = browser.host() {
                let mut obs_guard = self.observers.lock().unwrap_or_else(|e| e.into_inner());
                if let std::collections::hash_map::Entry::Vacant(e) = obs_guard.entry(slat_id) {
                    let mut observer = SlatDevToolsObserver::new(
                        slat_id,
                        Arc::clone(&bridge_ref),
                        Arc::clone(&emit_ref),
                    );
                    if let Some(reg) = host.add_dev_tools_message_observer(Some(&mut observer)) {
                        e.insert(reg);
                    }
                }
                drop(obs_guard);
                install_passkey_bridge(&browser, slat_id, &bridge_ref);
                host.set_focus(1);
            }
            browsers_ref
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(slat_id, browser);
        }
    }
}

fn spawn_ipc_thread(
    socket_path: PathBuf,
    in_tx: mpsc::Sender<HostMsg>,
) -> tokio::sync::mpsc::UnboundedSender<EngineMsg> {
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<EngineMsg>();
    std::thread::Builder::new()
        .name("slat-engine-ipc".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let Ok((mut reader, mut writer)) =
                    connect::<HostMsg, EngineMsg>(&socket_path).await
                else {
                    let _ = in_tx.send(HostMsg::Shutdown);
                    return;
                };

                let writer_task = tokio::spawn(async move {
                    while let Some(msg) = out_rx.recv().await {
                        if writer.send(&msg).await.is_err() {
                            break;
                        }
                    }
                });

                loop {
                    match reader.recv().await {
                        Ok(Some(msg)) => {
                            let is_shutdown = matches!(msg, HostMsg::Shutdown);
                            if in_tx.send(msg).is_err() || is_shutdown {
                                break;
                            }
                        }
                        Ok(None) => {
                            let _ = in_tx.send(HostMsg::Shutdown);
                            break;
                        }
                        Err(err) => {
                            eprintln!("slat-engine: IPC recv error: {err}");
                            let _ = in_tx.send(HostMsg::Shutdown);
                            break;
                        }
                    }
                }

                writer_task.abort();
                let _ = writer_task.await;
            });
        })
        .expect("spawn slat-engine-ipc thread");
    out_tx
}

fn url_matches_host(raw_url: &str, target_host: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw_url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    lower == target_host
        || (lower.len() > target_host.len()
            && lower.ends_with(target_host)
            && lower.as_bytes()[lower.len() - target_host.len() - 1] == b'.')
}

fn generate_session_farble_seed() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 8];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom")
        && f.read_exact(&mut bytes).is_ok()
    {
        let v = u64::from_le_bytes(bytes);
        return format!("{:016x}", if v == 0 { 1 } else { v });
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x51A7);
    let mix = nanos ^ ((u64::from(std::process::id())) << 32) ^ 0x9E37_79B9_7F4A_7C15;
    format!("{:016x}", if mix == 0 { 1 } else { mix })
}

fn pick_ephemeral_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or(0)
}

fn fetch_devtools_frontend_url(port: u16, target_url: &str) -> Option<String> {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};

    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let req =
        format!("GET /json/list HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;

    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw);
    let body = text.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(&text);
    let list: serde_json::Value = match serde_json::from_str(body.trim()) {
        Ok(v) => v,
        Err(err) => {
            eprintln!("slat-engine: failed to parse /json/list ({err}): {body}");
            return None;
        }
    };
    let items = list.as_array()?;

    let target_norm = target_url.trim_end_matches('/');
    let is_page_target = |v: &serde_json::Value| {
        v.get("type").and_then(|t| t.as_str()) == Some("page")
            && !v
                .get("url")
                .and_then(|u| u.as_str())
                .is_some_and(|u| u.contains("/devtools/") || u.starts_with("devtools://"))
    };

    let chosen = items
        .iter()
        .find(|v| {
            is_page_target(v)
                && v.get("url").and_then(|u| u.as_str()).is_some_and(|u| {
                    !target_norm.is_empty() && u.trim_end_matches('/') == target_norm
                })
        })
        .or_else(|| items.iter().find(|v| is_page_target(v)))?;

    let frontend = chosen
        .get("devtoolsFrontendUrl")
        .and_then(|u| u.as_str())
        .map(str::to_string)
        .or_else(|| {
            chosen.get("id").and_then(|id| id.as_str()).map(|id| {
                format!(
                    "devtools://devtools/bundled/inspector.html?ws=127.0.0.1:{port}/devtools/page/{id}"
                )
            })
        })?;

    if frontend.starts_with('/') {
        Some(format!("http://127.0.0.1:{port}{frontend}"))
    } else {
        Some(frontend)
    }
}

fn main() {
    let Ok(exe) = std::env::current_exe() else {
        std::process::exit(1);
    };

    let loader = library_loader::LibraryLoader::new(&exe, false);
    if !loader.load() {
        eprintln!("slat-engine: failed to load Chromium Embedded Framework.framework");
        std::process::exit(1);
    }
    let _ = cef::api_hash(cef::sys::CEF_API_VERSION_LAST, 0);

    init_ns_application();

    let (socket_path, raw_profile_dir, widevine_cdm_path) = parse_cli_args();
    let _ = std::fs::create_dir_all(&raw_profile_dir);
    let profile_dir = raw_profile_dir.canonicalize().unwrap_or(raw_profile_dir);

    let args = args::Args::new();
    let prefs_applied = Arc::new(Mutex::new(false));
    let policy = Arc::new(Mutex::new(RequestPolicyEngine::new(AdBlocker::new())));
    let farble_seed = generate_session_farble_seed();
    let debug_port = pick_ephemeral_port();
    let mut app = SlatCefApp::new(
        prefs_applied,
        Arc::clone(&policy),
        farble_seed,
        widevine_cdm_path,
        debug_port,
    );

    let exit_code = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if exit_code >= 0 {
        std::process::exit(exit_code);
    }

    let bundle_paths = slat_engine::bundle::resolve_engine_bundle_paths(&exe);

    let settings = Settings {
        size: std::mem::size_of::<Settings>(),
        no_sandbox: 0,
        browser_subprocess_path: CefString::from(
            bundle_paths
                .browser_subprocess_path
                .to_string_lossy()
                .as_ref(),
        ),
        framework_dir_path: bundle_paths
            .framework_dir_path
            .as_deref()
            .map(|p| CefString::from(p.to_string_lossy().as_ref()))
            .unwrap_or_default(),
        main_bundle_path: bundle_paths
            .main_bundle_path
            .as_deref()
            .map(|p| CefString::from(p.to_string_lossy().as_ref()))
            .unwrap_or_default(),
        external_message_pump: 1,
        windowless_rendering_enabled: 1,
        remote_debugging_port: i32::from(debug_port),
        root_cache_path: CefString::from(profile_dir.to_string_lossy().as_ref()),
        persist_session_cookies: 1,
        ..Default::default()
    };

    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    ) == 0
    {
        eprintln!("slat-engine: cef::initialize failed");
        std::process::exit(1);
    }

    let (in_tx, in_rx) = mpsc::channel::<HostMsg>();
    let host_tx = in_tx.clone();
    let out_tx = spawn_ipc_thread(socket_path, in_tx);
    let emit: MsgSink = Arc::new(move |msg| {
        let _ = out_tx.send(msg);
    });

    let mut runtime = EngineRuntime {
        browsers: Arc::new(Mutex::new(HashMap::new())),
        devtools_for_target: HashMap::new(),
        observers: Arc::new(Mutex::new(HashMap::new())),
        registry: Arc::new(Mutex::new(RenderRegistry::new())),
        policy,
        bridge_state: Arc::new(Mutex::new(BridgeState::default())),
        canceled_downloads: Arc::new(Mutex::new(HashSet::new())),
        finished_downloads: Arc::new(Mutex::new(HashSet::new())),
        profile_dir,
        container_contexts: HashMap::new(),
        filter_dir: slat_privacy::default_filter_dir().unwrap_or_else(std::env::temp_dir),
        debug_port,
        host_tx,
        emit,
    };

    loop {
        let mut drained = false;
        while let Ok(msg) = in_rx.try_recv() {
            drained = true;
            if !runtime.handle_host_msg(msg) {
                quit_message_loop();
                shutdown();
                return;
            }
        }
        do_message_loop_work();
        if !drained {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}
