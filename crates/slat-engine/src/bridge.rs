//! CEF CDP isolated-world DOM bridge (`Page.createIsolatedWorld` + `Runtime.addBinding`).

use cef::*;
use serde::{Deserialize, Serialize};
use slat_ipc::{EngineMsg, HintTarget, SlatId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use url::Url;

/// Embedded isolated-world script source.
pub const BRIDGE_JS: &str = include_str!("bridge.js");

/// Name of the CDP runtime binding installed on isolated worlds.
pub const BRIDGE_BINDING_NAME: &str = "__slatEmit";

/// Extracts an authoritative `scheme://host[:port]` origin from CEF's `frame.url()`.
///
/// Rejects opaque/non-web schemes (`about:`, `data:`, `javascript:`, `blob:`, `file:`)
/// and URLs without a valid host so page JS can never spoof an origin.
pub fn extract_authoritative_origin(frame_url: &str) -> Option<String> {
    let parsed = Url::parse(frame_url).ok()?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => return None,
    }
    let host = parsed.host_str()?;
    if host.is_empty() {
        return None;
    }
    let origin = parsed.origin().ascii_serialization();
    if origin == "null" { None } else { Some(origin) }
}

/// Raw JSON payload emitted from `bridge.js` via `Runtime.bindingCalled`.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum RawBridgeEvent {
    InputFocus {
        focused: bool,
    },
    HintsScanned {
        hints: Vec<HintTarget>,
    },
    OpenRequested {
        url: String,
    },
    LoginForm {
        has_username: bool,
        has_password: bool,
        is_new_password: bool,
    },
    LoginSubmitted {
        url: String,
        title: String,
        username: String,
        password: String,
    },
}

/// Parses a `Runtime.bindingCalled` payload from `bridge.js`, attaching the authoritative
/// `origin` derived from CEF `frame.url()` (never trusting any origin supplied by JS).
pub fn parse_binding_payload(
    raw_json: &str,
    slat_id: SlatId,
    frame_id: &str,
    authoritative_frame_url: &str,
) -> Option<EngineMsg> {
    let event: RawBridgeEvent = serde_json::from_str(raw_json).ok()?;
    match event {
        RawBridgeEvent::InputFocus { focused } => {
            Some(EngineMsg::SlatInputFocus { slat_id, focused })
        }
        RawBridgeEvent::HintsScanned { hints } => Some(EngineMsg::HintsScanned { slat_id, hints }),
        RawBridgeEvent::OpenRequested { url } => Some(EngineMsg::SlatOpenRequested {
            source_slat_id: slat_id,
            url,
        }),
        RawBridgeEvent::LoginForm {
            has_username,
            has_password,
            is_new_password,
        } => {
            let origin = extract_authoritative_origin(authoritative_frame_url)?;
            Some(EngineMsg::LoginFormDetected {
                slat_id,
                frame_id: frame_id.to_string(),
                origin,
                has_username,
                has_password,
                is_new_password,
            })
        }
        RawBridgeEvent::LoginSubmitted {
            url,
            title,
            username,
            password,
        } => {
            let origin = extract_authoritative_origin(authoritative_frame_url)?;
            let authoritative_url = if url.is_empty() {
                authoritative_frame_url.to_string()
            } else {
                url
            };
            Some(EngineMsg::LoginSubmitted {
                slat_id,
                origin,
                url: authoritative_url,
                title,
                username,
                password,
            })
        }
    }
}

/// Builds a CDP `Page.enable` JSON command.
pub fn cdp_page_enable_command(id: i32) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "id": id,
        "method": "Page.enable",
        "params": {}
    }))
    .unwrap_or_default()
}

/// Builds a CDP `Page.getFrameTree` JSON command so we can discover Chromium's CDP frame IDs.
pub fn cdp_get_frame_tree_command(id: i32) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "id": id,
        "method": "Page.getFrameTree",
        "params": {}
    }))
    .unwrap_or_default()
}

/// Builds a CDP `Runtime.enable` JSON command so `Runtime.bindingCalled` events are delivered.
pub fn cdp_runtime_enable_command(id: i32) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "id": id,
        "method": "Runtime.enable",
        "params": {}
    }))
    .unwrap_or_default()
}

/// Builds a CDP `Runtime.addBinding` JSON command.
pub fn cdp_add_binding_command(id: i32, binding_name: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "id": id,
        "method": "Runtime.addBinding",
        "params": { "name": binding_name }
    }))
    .unwrap_or_default()
}

/// Builds a CDP `Page.createIsolatedWorld` JSON command for `frame_id`.
pub fn cdp_create_isolated_world_command(id: i32, frame_id: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "id": id,
        "method": "Page.createIsolatedWorld",
        "params": {
            "frameId": frame_id,
            "worldName": "slat_isolated_bridge",
            "grantUniveralAccess": true
        }
    }))
    .unwrap_or_default()
}

/// Builds a CDP `Runtime.evaluate` JSON command targeting an isolated world `executionContextId`.
pub fn cdp_eval_in_context_command(id: i32, context_id: i64, expression: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "id": id,
        "method": "Runtime.evaluate",
        "params": {
            "expression": expression,
            "contextId": context_id,
            "silent": true
        }
    }))
    .unwrap_or_default()
}

/// Builds the JS call to inject cosmetic CSS inside the isolated world.
pub fn js_inject_cosmetic_css(css: &str) -> String {
    let encoded = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".to_string());
    format!("globalThis.__slatBridge && globalThis.__slatBridge.injectCosmeticCss({encoded});")
}

/// Builds the JS call to fill login credentials inside the isolated world.
pub fn js_fill_credentials(username: &str, password: &str, otp: Option<&str>) -> String {
    #[derive(Serialize)]
    struct FillArgs<'a> {
        username: &'a str,
        password: &'a str,
        otp: Option<&'a str>,
    }
    let encoded = serde_json::to_string(&FillArgs {
        username,
        password,
        otp,
    })
    .unwrap_or_else(|_| "{}".to_string());
    format!("globalThis.__slatBridge && globalThis.__slatBridge.fillCredentials({encoded});")
}

/// Tracks pending CDP requests -> `(SlatId, cdp_frame_id, executionContextId, frame_urls)`.
#[derive(Debug, Default)]
pub struct BridgeState {
    next_cdp_id: i32,
    pending_frame_trees: HashMap<i32, PendingFrameTree>,
    pending_worlds: HashMap<i32, PendingWorldSetup>,
    /// `(slat_id, cdp_frame_id) -> executionContextId`
    frame_contexts: HashMap<(SlatId, String), i64>,
    /// `(slat_id, cdp_frame_id) -> frame URL` from Chromium's `Page.getFrameTree`
    frame_urls: HashMap<(SlatId, String), String>,
    /// `slat_id -> main CDP frame id`
    main_frames: HashMap<SlatId, String>,
}

#[derive(Debug, Clone)]
pub struct PendingFrameTree {
    pub slat_id: SlatId,
    pub cosmetic_css: String,
}

#[derive(Debug, Clone)]
pub struct PendingWorldSetup {
    pub slat_id: SlatId,
    pub frame_id: String,
    pub is_main: bool,
    pub cosmetic_css: String,
}

impl BridgeState {
    pub fn alloc_cdp_id(&mut self) -> i32 {
        self.next_cdp_id = self.next_cdp_id.wrapping_add(1).max(1);
        self.next_cdp_id
    }

    pub fn register_pending_frame_tree(&mut self, cdp_id: i32, pending: PendingFrameTree) {
        self.pending_frame_trees.insert(cdp_id, pending);
    }

    pub fn take_pending_frame_tree(&mut self, cdp_id: i32) -> Option<PendingFrameTree> {
        self.pending_frame_trees.remove(&cdp_id)
    }

    pub fn register_pending_world(&mut self, cdp_id: i32, setup: PendingWorldSetup) {
        self.pending_worlds.insert(cdp_id, setup);
    }

    pub fn take_pending_world(&mut self, cdp_id: i32) -> Option<PendingWorldSetup> {
        self.pending_worlds.remove(&cdp_id)
    }

    pub fn set_frame_url(&mut self, slat_id: SlatId, frame_id: String, url: String) {
        self.frame_urls.insert((slat_id, frame_id), url);
    }

    pub fn frame_url(&self, slat_id: SlatId, frame_id: &str) -> Option<&str> {
        self.frame_urls
            .get(&(slat_id, frame_id.to_string()))
            .map(String::as_str)
    }

    pub fn set_context(&mut self, slat_id: SlatId, frame_id: String, is_main: bool, ctx_id: i64) {
        if is_main {
            self.main_frames.insert(slat_id, frame_id.clone());
        }
        self.frame_contexts.insert((slat_id, frame_id), ctx_id);
    }

    pub fn context_for_frame(&self, slat_id: SlatId, frame_id: &str) -> Option<i64> {
        self.frame_contexts
            .get(&(slat_id, frame_id.to_string()))
            .copied()
    }

    pub fn main_context_for_slat(&self, slat_id: SlatId) -> Option<i64> {
        let frame_id = self.main_frames.get(&slat_id)?;
        self.context_for_frame(slat_id, frame_id)
    }

    pub fn remove_slat(&mut self, slat_id: SlatId) {
        self.main_frames.remove(&slat_id);
        self.frame_contexts.retain(|(sid, _), _| *sid != slat_id);
        self.frame_urls.retain(|(sid, _), _| *sid != slat_id);
        self.pending_worlds.retain(|_, v| v.slat_id != slat_id);
        self.pending_frame_trees.retain(|_, v| v.slat_id != slat_id);
    }
}

/// Dispatches CDP setup for a committed frame (enables Page/Runtime, adds binding, queries `Page.getFrameTree`).
pub fn install_isolated_world_for_frame(
    browser: &Browser,
    slat_id: SlatId,
    _frame_id: &str,
    is_main: bool,
    cosmetic_css: String,
    state: &Arc<Mutex<BridgeState>>,
) {
    if !is_main {
        // Root `on_load_end` triggers `Page.getFrameTree` covering the whole frame tree;
        // still allow subframes to refresh `Page.getFrameTree` cleanly if loaded later.
    }
    let Some(host) = browser.host() else {
        return;
    };
    let (page_enable_id, runtime_enable_id, bind_id, tree_id) = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        let page_enable_id = guard.alloc_cdp_id();
        let runtime_enable_id = guard.alloc_cdp_id();
        let bind_id = guard.alloc_cdp_id();
        let tree_id = guard.alloc_cdp_id();
        guard.register_pending_frame_tree(
            tree_id,
            PendingFrameTree {
                slat_id,
                cosmetic_css,
            },
        );
        (page_enable_id, runtime_enable_id, bind_id, tree_id)
    };

    let enable_page = cdp_page_enable_command(page_enable_id);
    let _ = host.send_dev_tools_message(Some(&enable_page));

    let enable_runtime = cdp_runtime_enable_command(runtime_enable_id);
    let _ = host.send_dev_tools_message(Some(&enable_runtime));

    let add_binding = cdp_add_binding_command(bind_id, BRIDGE_BINDING_NAME);
    let _ = host.send_dev_tools_message(Some(&add_binding));

    let get_tree = cdp_get_frame_tree_command(tree_id);
    let _ = host.send_dev_tools_message(Some(&get_tree));
}

/// Evaluates an expression inside the cached isolated world for `slat_id` (or specific `frame_id`).
pub fn eval_in_isolated_world(
    browser: &Browser,
    slat_id: SlatId,
    frame_id: Option<&str>,
    expression: &str,
    state: &Arc<Mutex<BridgeState>>,
) -> bool {
    let Some(host) = browser.host() else {
        return false;
    };
    let (cdp_id, ctx_id) = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        let ctx_id = match frame_id {
            Some(fid) => guard
                .context_for_frame(slat_id, fid)
                .or_else(|| guard.main_context_for_slat(slat_id)),
            None => guard.main_context_for_slat(slat_id),
        };
        let Some(ctx_id) = ctx_id else {
            return false;
        };
        (guard.alloc_cdp_id(), ctx_id)
    };
    let cmd = cdp_eval_in_context_command(cdp_id, ctx_id, expression);
    host.send_dev_tools_message(Some(&cmd)) != 0
}

#[derive(Debug, Deserialize)]
struct CdpFrameInfo {
    id: String,
    #[serde(default)]
    url: String,
}

#[derive(Debug, Deserialize)]
struct CdpFrameTree {
    frame: CdpFrameInfo,
    #[serde(default, rename = "childFrames")]
    child_frames: Option<Vec<CdpFrameTree>>,
}

#[derive(Debug, Deserialize)]
struct GetFrameTreeResult {
    #[serde(rename = "frameTree")]
    frame_tree: CdpFrameTree,
}

fn flatten_frame_tree(node: &CdpFrameTree, is_main: bool, out: &mut Vec<(String, String, bool)>) {
    out.push((node.frame.id.clone(), node.frame.url.clone(), is_main));
    if let Some(ref children) = node.child_frames {
        for child in children {
            flatten_frame_tree(child, false, out);
        }
    }
}

#[derive(Debug, Deserialize)]
struct CreateWorldResult {
    #[serde(rename = "executionContextId")]
    execution_context_id: i64,
}

#[derive(Debug, Deserialize)]
struct BindingCalledParams {
    name: String,
    payload: String,
    #[serde(rename = "executionContextId")]
    execution_context_id: Option<i64>,
}

/// Callback sink used by CEF handlers to emit `EngineMsg` events back to `slat-app`.
pub type MsgSink = Arc<dyn Fn(EngineMsg) + Send + Sync>;

// Observes CDP `Page.createIsolatedWorld` responses and `Runtime.bindingCalled` events.
wrap_dev_tools_message_observer! {
    pub struct SlatDevToolsObserver {
        pub slat_id: SlatId,
        pub bridge_state: Arc<Mutex<BridgeState>>,
        pub emit: MsgSink,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            browser: Option<&mut Browser>,
            message_id: ::std::os::raw::c_int,
            success: ::std::os::raw::c_int,
            result: Option<&[u8]>,
        ) {
            let pending_tree = {
                let mut guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                guard.take_pending_frame_tree(message_id)
            };
            if let Some(tree_req) = pending_tree {
                if success == 0 {
                    return;
                }
                let Some(bytes) = result else {
                    return;
                };
                let Ok(parsed) = serde_json::from_slice::<GetFrameTreeResult>(bytes) else {
                    return;
                };
                let mut frames = Vec::new();
                flatten_frame_tree(&parsed.frame_tree, true, &mut frames);

                let mut world_commands = Vec::new();
                {
                    let mut guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                    for (fid, furl, is_main) in frames {
                        guard.set_frame_url(tree_req.slat_id, fid.clone(), furl.clone());
                        if is_main || furl.starts_with("http") || furl.starts_with("data:") {
                            let world_id = guard.alloc_cdp_id();
                            guard.register_pending_world(
                                world_id,
                                PendingWorldSetup {
                                    slat_id: tree_req.slat_id,
                                    frame_id: fid.clone(),
                                    is_main,
                                    cosmetic_css: if is_main {
                                        tree_req.cosmetic_css.clone()
                                    } else {
                                        String::new()
                                    },
                                },
                            );
                            world_commands.push(cdp_create_isolated_world_command(world_id, &fid));
                        }
                    }
                }
                if let Some(browser) = browser
                    && let Some(host) = browser.host()
                {
                    for cmd in world_commands {
                        let _ = host.send_dev_tools_message(Some(&cmd));
                    }
                }
                return;
            }

            if success == 0 {
                let mut guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                guard.take_pending_world(message_id);
                return;
            }
            let Some(setup) = ({
                let mut guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                guard.take_pending_world(message_id)
            }) else {
                return;
            };
            let Some(bytes) = result else {
                return;
            };
            let Ok(parsed) = serde_json::from_slice::<CreateWorldResult>(bytes) else {
                return;
            };
            let ctx_id = parsed.execution_context_id;

            let eval_id = {
                let mut guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                guard.set_context(setup.slat_id, setup.frame_id.clone(), setup.is_main, ctx_id);
                guard.alloc_cdp_id()
            };

            if let Some(browser) = browser
                && let Some(host) = browser.host()
            {
                let inject_cmd = cdp_eval_in_context_command(eval_id, ctx_id, BRIDGE_JS);
                let _ = host.send_dev_tools_message(Some(&inject_cmd));

                if !setup.cosmetic_css.is_empty() {
                    let css_id = {
                        let mut guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                        guard.alloc_cdp_id()
                    };
                    let css_js = js_inject_cosmetic_css(&setup.cosmetic_css);
                    let css_cmd = cdp_eval_in_context_command(css_id, ctx_id, &css_js);
                    let _ = host.send_dev_tools_message(Some(&css_cmd));
                }
            }
        }

        fn on_dev_tools_event(
            &self,
            browser: Option<&mut Browser>,
            method: Option<&CefString>,
            params: Option<&[u8]>,
        ) {
            let Some(method) = method else {
                return;
            };
            if method.to_string() != "Runtime.bindingCalled" {
                return;
            }
            let Some(bytes) = params else {
                return;
            };
            let Ok(event) = serde_json::from_slice::<BindingCalledParams>(bytes) else {
                return;
            };
            if event.name != BRIDGE_BINDING_NAME {
                return;
            }

            let (matched_frame_id, cached_url) = {
                let guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                let matched = event.execution_context_id.and_then(|ctx_id| {
                    guard
                        .frame_contexts
                        .iter()
                        .find(|((sid, _), cid)| *sid == self.slat_id && **cid == ctx_id)
                        .map(|((_, fid), _)| fid.clone())
                });
                let cached = matched
                    .as_deref()
                    .and_then(|fid| guard.frame_url(self.slat_id, fid).map(str::to_string));
                (matched, cached)
            };

            let fallback_main_url = browser
                .and_then(|b| b.main_frame())
                .map(|f| CefString::from(&f.url()).to_string())
                .unwrap_or_default();
            let frame_id = matched_frame_id.unwrap_or_default();
            let frame_url = cached_url
                .filter(|u| !u.is_empty())
                .unwrap_or(fallback_main_url);

            if let Some(msg) =
                parse_binding_payload(&event.payload, self.slat_id, &frame_id, &frame_url)
            {
                (self.emit)(msg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authoritative_origin_extractor_rejects_opaque_and_extracts_web_origin() {
        assert_eq!(
            extract_authoritative_origin("https://github.com/login?next=/dashboard"),
            Some("https://github.com".to_string())
        );
        assert_eq!(
            extract_authoritative_origin("http://localhost:3000/auth"),
            Some("http://localhost:3000".to_string())
        );
        assert_eq!(extract_authoritative_origin("data:text/html,hi"), None);
        assert_eq!(extract_authoritative_origin("about:blank"), None);
        assert_eq!(extract_authoritative_origin("file:///etc/passwd"), None);
    }

    #[test]
    fn binding_payload_uses_cef_frame_url_as_authoritative_origin() {
        let raw = r#"{"kind":"login_submitted","url":"https://evil.example/fake","title":"Sign in","username":"alice","password":"secret"}"#;
        let msg = parse_binding_payload(
            raw,
            SlatId(7),
            "frame-42",
            "https://accounts.example.com:8443/signin",
        )
        .expect("parsed login submission");
        assert_eq!(
            msg,
            EngineMsg::LoginSubmitted {
                slat_id: SlatId(7),
                origin: "https://accounts.example.com:8443".to_string(),
                url: "https://evil.example/fake".to_string(),
                title: "Sign in".to_string(),
                username: "alice".to_string(),
                password: "secret".to_string(),
            }
        );
    }

    #[test]
    fn binding_payload_parses_input_focus_and_hints() {
        let focus = parse_binding_payload(
            r#"{"kind":"input_focus","focused":true}"#,
            SlatId(1),
            "main",
            "https://example.com",
        )
        .unwrap();
        assert_eq!(
            focus,
            EngineMsg::SlatInputFocus {
                slat_id: SlatId(1),
                focused: true
            }
        );

        let hints = parse_binding_payload(
            r#"{"kind":"hints_scanned","hints":[{"id":3,"x":10.0,"y":20.0,"width":50.0,"height":18.0,"tag":"a"}]}"#,
            SlatId(2),
            "main",
            "https://example.com",
        )
        .unwrap();
        match hints {
            EngineMsg::HintsScanned { slat_id, hints } => {
                assert_eq!(slat_id, SlatId(2));
                assert_eq!(hints.len(), 1);
                assert_eq!(hints[0].id, 3);
            }
            other => panic!("unexpected msg: {other:?}"),
        }
    }

    #[test]
    fn cdp_command_builders_produce_valid_json() {
        let page_en =
            serde_json::from_slice::<serde_json::Value>(&cdp_page_enable_command(1)).unwrap();
        assert_eq!(page_en["method"], "Page.enable");

        let rt_en =
            serde_json::from_slice::<serde_json::Value>(&cdp_runtime_enable_command(2)).unwrap();
        assert_eq!(rt_en["method"], "Runtime.enable");

        let tree =
            serde_json::from_slice::<serde_json::Value>(&cdp_get_frame_tree_command(3)).unwrap();
        assert_eq!(tree["method"], "Page.getFrameTree");

        let add = serde_json::from_slice::<serde_json::Value>(&cdp_add_binding_command(
            4,
            BRIDGE_BINDING_NAME,
        ))
        .unwrap();
        assert_eq!(add["method"], "Runtime.addBinding");

        let world = serde_json::from_slice::<serde_json::Value>(
            &cdp_create_isolated_world_command(5, "F-1"),
        )
        .unwrap();
        assert_eq!(world["method"], "Page.createIsolatedWorld");
        assert_eq!(world["params"]["frameId"], "F-1");
    }
}
