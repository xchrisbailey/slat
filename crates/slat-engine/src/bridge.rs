//! CEF CDP isolated-world DOM bridge (`Page.createIsolatedWorld` + `Runtime.addBinding`).

use cef::*;
use serde::{Deserialize, Serialize};
use slat_ipc::{EngineMsg, HintTarget, PasskeyReplyPayload, SlatId};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use url::Url;

/// Embedded isolated-world script source.
pub const BRIDGE_JS: &str = include_str!("bridge.js");

/// Name of the CDP runtime binding installed on isolated worlds.
pub const BRIDGE_BINDING_NAME: &str = "__slatEmit";

/// Isolated world dedicated to relaying WebAuthn / Passkey messages.
pub const PASSKEY_WORLD_NAME: &str = "slat_passkey_bridge";

/// CDP runtime binding exposed strictly inside [`PASSKEY_WORLD_NAME`].
pub const PASSKEY_BINDING_NAME: &str = "__slatPasskeyEmit";

/// Main-world `document_start` script intercepting WebAuthn Passkey calls.
pub const PASSKEY_HOOK_JS: &str = include_str!("passkey_hook.js");

/// Isolated-world `document_start` script bridging a trusted `MessagePort` to [`PASSKEY_BINDING_NAME`].
pub const PASSKEY_RELAY_JS: &str = include_str!("passkey_relay.js");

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

/// Builds a CDP `Runtime.addBinding` JSON command scoped to `execution_context_name`.
pub fn cdp_add_binding_for_world_command(
    id: i32,
    binding_name: &str,
    execution_context_name: &str,
) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "id": id,
        "method": "Runtime.addBinding",
        "params": {
            "name": binding_name,
            "executionContextName": execution_context_name
        }
    }))
    .unwrap_or_default()
}

/// Builds a CDP `Page.addScriptToEvaluateOnNewDocument` JSON command.
pub fn cdp_add_script_on_new_document_command(
    id: i32,
    source: &str,
    world_name: Option<&str>,
    run_immediately: bool,
) -> Vec<u8> {
    let mut params = serde_json::json!({
        "source": source,
        "runImmediately": run_immediately
    });
    if let Some(world) = world_name
        && let Some(obj) = params.as_object_mut()
    {
        obj.insert(
            "worldName".to_string(),
            serde_json::Value::String(world.to_string()),
        );
    }
    serde_json::to_vec(&serde_json::json!({
        "id": id,
        "method": "Page.addScriptToEvaluateOnNewDocument",
        "params": params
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

/// Builds the JS call to deliver a passkey reply into `PASSKEY_WORLD_NAME`.
pub fn js_deliver_passkey_reply(local_id: u64, reply: &PasskeyReplyPayload) -> String {
    let wire = match reply {
        PasskeyReplyPayload::Capabilities { ready } => serde_json::json!({
            "id": local_id,
            "ok": true,
            "result": { "ready": ready }
        }),
        PasskeyReplyPayload::Created(c) => serde_json::json!({
            "id": local_id,
            "ok": true,
            "result": {
                "credentialId": c.credential_id,
                "clientDataJSON": c.client_data_json,
                "attestationObject": c.attestation_object,
                "authenticatorData": c.authenticator_data,
                "publicKey": c.public_key
            }
        }),
        PasskeyReplyPayload::Assertion(a) => serde_json::json!({
            "id": local_id,
            "ok": true,
            "result": {
                "credentialId": a.credential_id,
                "clientDataJSON": a.client_data_json,
                "authenticatorData": a.authenticator_data,
                "signature": a.signature,
                "userHandle": a.user_handle
            }
        }),
        PasskeyReplyPayload::Fallback => serde_json::json!({
            "id": local_id,
            "fallback": true
        }),
        PasskeyReplyPayload::Error { name, message } => serde_json::json!({
            "id": local_id,
            "ok": false,
            "error": { "name": name, "message": message }
        }),
    };
    let encoded = serde_json::to_string(&wire).unwrap_or_else(|_| "null".to_string());
    format!("globalThis.__slatPasskeyDeliver && globalThis.__slatPasskeyDeliver({encoded});")
}

#[derive(Debug, Clone)]
pub struct PasskeyContextInfo {
    pub frame_id: String,
    pub origin: String,
}

#[derive(Debug, Clone)]
pub struct PendingPasskeyTarget {
    pub ctx_id: i64,
    pub local_id: u64,
    pub frame_id: String,
}

/// Tracks pending CDP requests -> `(SlatId, cdp_frame_id, executionContextId, frame_urls, passkeys)`.
#[derive(Debug, Default)]
pub struct BridgeState {
    next_cdp_id: i32,
    next_passkey_request_id: u64,
    pending_frame_trees: HashMap<i32, PendingFrameTree>,
    pending_worlds: HashMap<i32, PendingWorldSetup>,
    /// `(slat_id, cdp_frame_id) -> executionContextId`
    frame_contexts: HashMap<(SlatId, String), i64>,
    /// `(slat_id, cdp_frame_id) -> frame URL` from Chromium's `Page.getFrameTree` / `frameNavigated`
    frame_urls: HashMap<(SlatId, String), String>,
    /// `(slat_id, cdp_frame_id) -> Blink SecurityOrigin` from default-world `Runtime.executionContextCreated`
    frame_default_origins: HashMap<(SlatId, String), String>,
    /// `(slat_id, cdp_frame_id) -> parent CDP frame id`
    frame_parents: HashMap<(SlatId, String), Option<String>>,
    /// `slat_id -> main CDP frame id`
    main_frames: HashMap<SlatId, String>,
    /// `slat_id`s where document-start passkey hooks have been registered
    passkey_installed: HashSet<SlatId>,
    /// `slat_id -> pending relay script cdp_id` waiting for CDP registration ack before initial load
    awaiting_passkey_ack: HashMap<SlatId, i32>,
    /// `(slat_id, relay_cdp_id) -> initial URL` to load once CDP hooks are armed
    pending_initial_navigations: HashMap<(SlatId, i32), String>,
    /// `(slat_id, executionContextId)` for contexts belonging to `PASSKEY_WORLD_NAME`
    passkey_contexts: HashMap<(SlatId, i64), PasskeyContextInfo>,
    /// `(slat_id, request_id)` -> reply target for pending WebAuthn ceremonies
    pending_passkeys: HashMap<(SlatId, u64), PendingPasskeyTarget>,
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
        self.frame_default_origins
            .retain(|(sid, _), _| *sid != slat_id);
        self.frame_parents.retain(|(sid, _), _| *sid != slat_id);
        self.pending_worlds.retain(|_, v| v.slat_id != slat_id);
        self.pending_frame_trees.retain(|_, v| v.slat_id != slat_id);
        self.passkey_installed.remove(&slat_id);
        self.awaiting_passkey_ack.remove(&slat_id);
        self.pending_initial_navigations
            .retain(|(sid, _), _| *sid != slat_id);
        self.passkey_contexts.retain(|(sid, _), _| *sid != slat_id);
        self.pending_passkeys.retain(|(sid, _), _| *sid != slat_id);
    }

    pub fn mark_passkey_installed(&mut self, slat_id: SlatId) -> bool {
        self.passkey_installed.insert(slat_id)
    }

    pub fn queue_initial_navigation_before_ack(&mut self, slat_id: SlatId, url: String) {
        self.pending_initial_navigations.insert((slat_id, 0), url);
    }

    pub fn arm_passkey_ack(&mut self, slat_id: SlatId, relay_cdp_id: i32) {
        self.awaiting_passkey_ack.insert(slat_id, relay_cdp_id);
        if let Some(url) = self.pending_initial_navigations.remove(&(slat_id, 0)) {
            self.pending_initial_navigations
                .insert((slat_id, relay_cdp_id), url);
        }
    }

    pub fn update_pending_navigation_if_waiting(&mut self, slat_id: SlatId, url: &str) -> bool {
        if let Some(&relay_id) = self.awaiting_passkey_ack.get(&slat_id) {
            self.pending_initial_navigations
                .insert((slat_id, relay_id), url.to_string());
            return true;
        }
        false
    }

    pub fn take_pending_initial_navigation(
        &mut self,
        slat_id: SlatId,
        cdp_id: i32,
    ) -> Option<String> {
        let url = self
            .pending_initial_navigations
            .remove(&(slat_id, cdp_id))?;
        if self.awaiting_passkey_ack.get(&slat_id).copied() == Some(cdp_id) {
            self.awaiting_passkey_ack.remove(&slat_id);
        }
        Some(url)
    }

    pub fn register_passkey_context(
        &mut self,
        slat_id: SlatId,
        ctx_id: i64,
        frame_id: String,
        origin: String,
    ) {
        self.passkey_contexts
            .insert((slat_id, ctx_id), PasskeyContextInfo { frame_id, origin });
    }

    pub fn passkey_context(&self, slat_id: SlatId, ctx_id: i64) -> Option<&PasskeyContextInfo> {
        self.passkey_contexts.get(&(slat_id, ctx_id))
    }

    pub fn remove_passkey_context(&mut self, slat_id: SlatId, ctx_id: i64) -> Vec<u64> {
        self.passkey_contexts.remove(&(slat_id, ctx_id));
        let mut aborted = Vec::new();
        self.pending_passkeys.retain(|(sid, req_id), target| {
            if *sid == slat_id && target.ctx_id == ctx_id {
                aborted.push(*req_id);
                false
            } else {
                true
            }
        });
        aborted
    }

    pub fn clear_passkey_contexts(&mut self, slat_id: SlatId) -> Vec<u64> {
        self.passkey_contexts.retain(|(sid, _), _| *sid != slat_id);
        self.frame_default_origins
            .retain(|(sid, _), _| *sid != slat_id);
        let mut aborted = Vec::new();
        self.pending_passkeys.retain(|(sid, req_id), _| {
            if *sid == slat_id {
                aborted.push(*req_id);
                false
            } else {
                true
            }
        });
        aborted
    }

    pub fn set_frame_info(
        &mut self,
        slat_id: SlatId,
        frame_id: String,
        parent_id: Option<String>,
        url: String,
    ) {
        if parent_id.is_none() {
            self.main_frames.insert(slat_id, frame_id.clone());
        }
        self.frame_parents
            .insert((slat_id, frame_id.clone()), parent_id);
        self.frame_urls.insert((slat_id, frame_id), url);
    }

    pub fn set_frame_parent(
        &mut self,
        slat_id: SlatId,
        frame_id: String,
        parent_id: Option<String>,
    ) {
        if parent_id.is_none() {
            self.main_frames.insert(slat_id, frame_id.clone());
        }
        self.frame_parents.insert((slat_id, frame_id), parent_id);
    }

    pub fn set_frame_default_origin(&mut self, slat_id: SlatId, frame_id: String, origin: String) {
        self.frame_default_origins
            .insert((slat_id, frame_id), origin);
    }

    pub fn remove_frame(&mut self, slat_id: SlatId, frame_id: &str) {
        let key = (slat_id, frame_id.to_string());
        self.frame_parents.remove(&key);
        self.frame_urls.remove(&key);
        self.frame_default_origins.remove(&key);
        self.frame_contexts.remove(&key);
    }

    pub fn alloc_passkey_request(
        &mut self,
        slat_id: SlatId,
        ctx_id: i64,
        local_id: u64,
        frame_id: String,
    ) -> u64 {
        self.next_passkey_request_id = self.next_passkey_request_id.wrapping_add(1).max(1);
        let request_id = self.next_passkey_request_id;
        self.pending_passkeys.insert(
            (slat_id, request_id),
            PendingPasskeyTarget {
                ctx_id,
                local_id,
                frame_id,
            },
        );
        request_id
    }

    pub fn take_passkey_target(
        &mut self,
        slat_id: SlatId,
        request_id: u64,
    ) -> Option<PendingPasskeyTarget> {
        self.pending_passkeys.remove(&(slat_id, request_id))
    }

    pub fn remove_passkey_by_local_id(
        &mut self,
        slat_id: SlatId,
        ctx_id: i64,
        local_id: u64,
    ) -> Option<u64> {
        let req_id = self
            .pending_passkeys
            .iter()
            .find(|((sid, _), target)| {
                *sid == slat_id && target.ctx_id == ctx_id && target.local_id == local_id
            })
            .map(|((_, id), _)| *id)?;
        self.pending_passkeys.remove(&(slat_id, req_id));
        Some(req_id)
    }

    fn frame_origin(
        &self,
        slat_id: SlatId,
        frame_id: &str,
        fallback_main_url: &str,
    ) -> Option<String> {
        if let Some(origin) = self
            .frame_urls
            .get(&(slat_id, frame_id.to_string()))
            .filter(|u| !u.is_empty())
            .and_then(|u| extract_authoritative_origin(u))
        {
            return Some(origin);
        }
        if let Some(origin) = self
            .frame_default_origins
            .get(&(slat_id, frame_id.to_string()))
            .filter(|u| !u.is_empty())
            .and_then(|u| extract_authoritative_origin(u))
        {
            return Some(origin);
        }
        let is_known_root = self.main_frames.get(&slat_id).map(String::as_str) == Some(frame_id)
            || matches!(
                self.frame_parents.get(&(slat_id, frame_id.to_string())),
                Some(None)
            );
        if is_known_root || !self.main_frames.contains_key(&slat_id) {
            return extract_authoritative_origin(fallback_main_url);
        }
        None
    }

    /// Resolves the canonical web origin for `frame_id`, verifying that every ancestor frame up to
    /// the top-level frame shares that exact same origin.
    pub fn verified_same_origin(
        &self,
        slat_id: SlatId,
        frame_id: &str,
        context_origin: &str,
        fallback_main_url: &str,
    ) -> Option<String> {
        if frame_id.is_empty() {
            return None;
        }
        let is_known_root = self.main_frames.get(&slat_id).map(String::as_str) == Some(frame_id)
            || matches!(
                self.frame_parents.get(&(slat_id, frame_id.to_string())),
                Some(None)
            );
        let leaf_origin = self
            .frame_origin(slat_id, frame_id, fallback_main_url)
            .or_else(|| {
                if is_known_root || !self.main_frames.contains_key(&slat_id) {
                    extract_authoritative_origin(context_origin)
                } else {
                    None
                }
            })?;

        let mut cur = frame_id;
        for _ in 0..64 {
            let Some(parent_opt) = self.frame_parents.get(&(slat_id, cur.to_string())) else {
                // Only allow unrecorded parent when this frame is the known/assumed root.
                return if cur == frame_id
                    && (is_known_root || !self.main_frames.contains_key(&slat_id))
                {
                    Some(leaf_origin)
                } else {
                    None
                };
            };
            let Some(parent_id) = parent_opt.as_deref() else {
                return Some(leaf_origin);
            };
            let parent_origin = self.frame_origin(slat_id, parent_id, fallback_main_url)?;
            if parent_origin != leaf_origin {
                return None;
            }
            cur = parent_id;
        }
        None
    }
}

fn generate_passkey_nonce() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom")
        && f.read_exact(&mut bytes).is_ok()
    {
        return bytes.iter().map(|b| format!("{b:02x}")).collect();
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0x51A7);
    format!("{:032x}", nanos ^ ((std::process::id() as u128) << 64))
}

/// Installs document-start main-world WebAuthn hooks and isolated relay binding for `slat_id`.
pub fn install_passkey_bridge(browser: &Browser, slat_id: SlatId, state: &Arc<Mutex<BridgeState>>) {
    let Some(host) = browser.host() else {
        return;
    };
    let nonce = generate_passkey_nonce();
    let nonce_lit = serde_json::to_string(&nonce).unwrap_or_else(|_| "\"slat\"".to_string());
    let hook_src = PASSKEY_HOOK_JS.replace("__SLAT_PASSKEY_NONCE__", &nonce_lit);
    let relay_src = PASSKEY_RELAY_JS.replace("__SLAT_PASSKEY_NONCE__", &nonce_lit);

    let (page_id, rt_id, bind_id, hook_id, relay_id) = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.mark_passkey_installed(slat_id) {
            return;
        }
        let page_id = guard.alloc_cdp_id();
        let rt_id = guard.alloc_cdp_id();
        let bind_id = guard.alloc_cdp_id();
        let hook_id = guard.alloc_cdp_id();
        let relay_id = guard.alloc_cdp_id();
        guard.arm_passkey_ack(slat_id, relay_id);
        (page_id, rt_id, bind_id, hook_id, relay_id)
    };

    for cmd in [
        cdp_page_enable_command(page_id),
        cdp_runtime_enable_command(rt_id),
        cdp_add_binding_for_world_command(bind_id, PASSKEY_BINDING_NAME, PASSKEY_WORLD_NAME),
        cdp_add_script_on_new_document_command(hook_id, &hook_src, None, true),
        cdp_add_script_on_new_document_command(
            relay_id,
            &relay_src,
            Some(PASSKEY_WORLD_NAME),
            true,
        ),
    ] {
        let _ = host.send_dev_tools_message(Some(&cmd));
    }
}

/// Delivers a `PasskeyReplyPayload` back into the pending WebAuthn call in `slat_id`.
pub fn deliver_passkey_reply(
    browser: &Browser,
    slat_id: SlatId,
    request_id: u64,
    reply: &PasskeyReplyPayload,
    state: &Arc<Mutex<BridgeState>>,
) -> bool {
    let Some(host) = browser.host() else {
        return false;
    };
    let (cdp_id, ctx_id, local_id) = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(target) = guard.take_passkey_target(slat_id, request_id) else {
            return false;
        };
        (guard.alloc_cdp_id(), target.ctx_id, target.local_id)
    };
    let expr = js_deliver_passkey_reply(local_id, reply);
    let cmd = cdp_eval_in_context_command(cdp_id, ctx_id, &expr);
    host.send_dev_tools_message(Some(&cmd)) != 0
}

fn deliver_immediate_passkey_reply(
    browser: Option<&mut Browser>,
    ctx_id: i64,
    local_id: u64,
    reply: &PasskeyReplyPayload,
    state: &Arc<Mutex<BridgeState>>,
) {
    let Some(browser) = browser else {
        return;
    };
    let Some(host) = browser.host() else {
        return;
    };
    let cdp_id = state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .alloc_cdp_id();
    let expr = js_deliver_passkey_reply(local_id, reply);
    let cmd = cdp_eval_in_context_command(cdp_id, ctx_id, &expr);
    let _ = host.send_dev_tools_message(Some(&cmd));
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
    #[serde(default, rename = "parentId")]
    parent_id: Option<String>,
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

fn flatten_frame_tree(
    node: &CdpFrameTree,
    is_main: bool,
    out: &mut Vec<(String, Option<String>, String, bool)>,
) {
    let parent = if is_main {
        None
    } else {
        node.frame.parent_id.clone()
    };
    out.push((
        node.frame.id.clone(),
        parent,
        node.frame.url.clone(),
        is_main,
    ));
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
struct ExecutionContextAuxData {
    #[serde(default, rename = "frameId")]
    frame_id: String,
    #[serde(default, rename = "isDefault")]
    is_default: bool,
}

#[derive(Debug, Deserialize)]
struct ExecutionContextDesc {
    id: i64,
    #[serde(default)]
    origin: String,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "auxData")]
    aux_data: Option<ExecutionContextAuxData>,
}

#[derive(Debug, Deserialize)]
struct ExecutionContextCreatedParams {
    context: ExecutionContextDesc,
}

#[derive(Debug, Deserialize)]
struct ExecutionContextDestroyedParams {
    #[serde(rename = "executionContextId")]
    execution_context_id: i64,
}

#[derive(Debug, Deserialize)]
struct FrameAttachedParams {
    #[serde(rename = "frameId")]
    frame_id: String,
    #[serde(rename = "parentFrameId")]
    parent_frame_id: String,
}

#[derive(Debug, Deserialize)]
struct FrameDetachedParams {
    #[serde(rename = "frameId")]
    frame_id: String,
}

#[derive(Debug, Deserialize)]
struct FrameNavigatedParams {
    frame: CdpFrameInfo,
}

#[derive(Debug, Deserialize)]
struct PasskeyUserPayload {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "displayName")]
    display_name: String,
}

#[derive(Debug, Deserialize)]
struct PasskeyCreatePayload {
    challenge: String,
    #[serde(default, rename = "rpId")]
    rp_id: Option<String>,
    user: PasskeyUserPayload,
    #[serde(default)]
    algorithms: Option<Vec<Option<i32>>>,
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default, rename = "userVerification")]
    user_verification: Option<String>,
    #[serde(default)]
    attachment: Option<String>,
    #[serde(default)]
    attestation: Option<String>,
    #[serde(default, rename = "hasUnsupportedExtensions")]
    has_unsupported_extensions: bool,
}

#[derive(Debug, Deserialize)]
struct PasskeyGetPayload {
    challenge: String,
    #[serde(default, rename = "rpId")]
    rp_id: Option<String>,
    #[serde(default)]
    allow: Option<Vec<Option<String>>>,
    #[serde(default, rename = "userVerification")]
    user_verification: Option<String>,
    #[serde(default)]
    mediation: Option<String>,
    #[serde(default, rename = "hasUnsupportedExtensions")]
    has_unsupported_extensions: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum RawPasskeyMessage {
    Capabilities {
        id: u64,
    },
    Create {
        id: u64,
        payload: PasskeyCreatePayload,
    },
    Get {
        id: u64,
        payload: PasskeyGetPayload,
    },
    Cancel {
        id: u64,
    },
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
            let pending_nav = {
                let mut guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                guard.take_pending_initial_navigation(self.slat_id, message_id)
            };
            if let Some(target_url) = pending_nav {
                if !target_url.is_empty()
                    && target_url != "about:blank"
                    && let Some(b) = browser
                    && let Some(frame) = b.main_frame()
                {
                    let cef_url = CefString::from(target_url.as_str());
                    frame.load_url(Some(&cef_url));
                }
                return;
            }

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
                    for (fid, parent_id, furl, is_main) in frames {
                        guard.set_frame_info(tree_req.slat_id, fid.clone(), parent_id, furl.clone());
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
            let method_name = method.to_string();
            let Some(bytes) = params else {
                return;
            };

            match method_name.as_str() {
                "Runtime.executionContextCreated" => {
                    if let Ok(parsed) = serde_json::from_slice::<ExecutionContextCreatedParams>(bytes)
                        && let Some(aux) = parsed.context.aux_data
                        && !aux.frame_id.is_empty()
                    {
                        let mut guard =
                            self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                        if aux.is_default && !parsed.context.origin.is_empty() {
                            guard.set_frame_default_origin(
                                self.slat_id,
                                aux.frame_id.clone(),
                                parsed.context.origin.clone(),
                            );
                        }
                        if parsed.context.name == PASSKEY_WORLD_NAME {
                            guard.register_passkey_context(
                                self.slat_id,
                                parsed.context.id,
                                aux.frame_id,
                                parsed.context.origin,
                            );
                        }
                    }
                    return;
                }
                "Runtime.executionContextDestroyed" => {
                    if let Ok(parsed) = serde_json::from_slice::<ExecutionContextDestroyedParams>(bytes)
                    {
                        let aborted = self
                            .bridge_state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove_passkey_context(self.slat_id, parsed.execution_context_id);
                        for request_id in aborted {
                            (self.emit)(EngineMsg::PasskeyCancelled {
                                slat_id: self.slat_id,
                                request_id,
                            });
                        }
                    }
                    return;
                }
                "Runtime.executionContextsCleared" => {
                    let aborted = self
                        .bridge_state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clear_passkey_contexts(self.slat_id);
                    for request_id in aborted {
                        (self.emit)(EngineMsg::PasskeyCancelled {
                            slat_id: self.slat_id,
                            request_id,
                        });
                    }
                    return;
                }
                "Page.frameAttached" => {
                    if let Ok(parsed) = serde_json::from_slice::<FrameAttachedParams>(bytes) {
                        self.bridge_state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .set_frame_parent(
                                self.slat_id,
                                parsed.frame_id,
                                Some(parsed.parent_frame_id),
                            );
                    }
                    return;
                }
                "Page.frameDetached" => {
                    if let Ok(parsed) = serde_json::from_slice::<FrameDetachedParams>(bytes) {
                        self.bridge_state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove_frame(self.slat_id, &parsed.frame_id);
                    }
                    return;
                }
                "Page.frameNavigated" => {
                    if let Ok(parsed) = serde_json::from_slice::<FrameNavigatedParams>(bytes) {
                        self.bridge_state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .set_frame_info(
                                self.slat_id,
                                parsed.frame.id,
                                parsed.frame.parent_id,
                                parsed.frame.url,
                            );
                    }
                    return;
                }
                "Runtime.bindingCalled" => {}
                _ => return,
            }

            let Ok(event) = serde_json::from_slice::<BindingCalledParams>(bytes) else {
                return;
            };

            if event.name == PASSKEY_BINDING_NAME {
                let Some(ctx_id) = event.execution_context_id else {
                    return;
                };
                let Ok(msg) = serde_json::from_str::<RawPasskeyMessage>(&event.payload) else {
                    return;
                };
                let fallback_main_url = browser
                    .as_deref()
                    .and_then(|b| b.main_frame())
                    .map(|f| CefString::from(&f.url()).to_string())
                    .unwrap_or_default();

                enum PasskeyDispatch {
                    Emit(EngineMsg),
                    Immediate {
                        local_id: u64,
                        reply: PasskeyReplyPayload,
                    },
                }

                let dispatch = {
                    let mut guard = self.bridge_state.lock().unwrap_or_else(|e| e.into_inner());
                    let Some(ctx_info) = guard.passkey_context(self.slat_id, ctx_id).cloned() else {
                        return;
                    };
                    match msg {
                        RawPasskeyMessage::Cancel { id } => guard
                            .remove_passkey_by_local_id(self.slat_id, ctx_id, id)
                            .map(|request_id| {
                                PasskeyDispatch::Emit(EngineMsg::PasskeyCancelled {
                                    slat_id: self.slat_id,
                                    request_id,
                                })
                            }),
                        RawPasskeyMessage::Capabilities { id } => {
                            if let Some(origin) = guard.verified_same_origin(
                                self.slat_id,
                                &ctx_info.frame_id,
                                &ctx_info.origin,
                                &fallback_main_url,
                            ) {
                                let request_id = guard.alloc_passkey_request(
                                    self.slat_id,
                                    ctx_id,
                                    id,
                                    ctx_info.frame_id,
                                );
                                Some(PasskeyDispatch::Emit(
                                    EngineMsg::PasskeyCapabilitiesRequested {
                                        slat_id: self.slat_id,
                                        request_id,
                                        origin,
                                    },
                                ))
                            } else {
                                Some(PasskeyDispatch::Immediate {
                                    local_id: id,
                                    reply: PasskeyReplyPayload::Capabilities { ready: false },
                                })
                            }
                        }
                        RawPasskeyMessage::Create { id, payload } => {
                            if let Some(origin) = guard.verified_same_origin(
                                self.slat_id,
                                &ctx_info.frame_id,
                                &ctx_info.origin,
                                &fallback_main_url,
                            ) {
                                let request_id = guard.alloc_passkey_request(
                                    self.slat_id,
                                    ctx_id,
                                    id,
                                    ctx_info.frame_id,
                                );
                                Some(PasskeyDispatch::Emit(
                                    EngineMsg::PasskeyCreateRequested {
                                        slat_id: self.slat_id,
                                        request_id,
                                        origin,
                                        rp_id: payload.rp_id,
                                        challenge: payload.challenge,
                                        user_id: payload.user.id,
                                        user_name: payload.user.name,
                                        user_display_name: payload.user.display_name,
                                        algorithms: payload.algorithms,
                                        exclude: payload.exclude,
                                        user_verification: payload.user_verification,
                                        attachment: payload.attachment,
                                        attestation: payload.attestation,
                                        has_unsupported_extensions: payload
                                            .has_unsupported_extensions,
                                    },
                                ))
                            } else {
                                Some(PasskeyDispatch::Immediate {
                                    local_id: id,
                                    reply: PasskeyReplyPayload::Fallback,
                                })
                            }
                        }
                        RawPasskeyMessage::Get { id, payload } => {
                            if let Some(origin) = guard.verified_same_origin(
                                self.slat_id,
                                &ctx_info.frame_id,
                                &ctx_info.origin,
                                &fallback_main_url,
                            ) {
                                let request_id = guard.alloc_passkey_request(
                                    self.slat_id,
                                    ctx_id,
                                    id,
                                    ctx_info.frame_id,
                                );
                                Some(PasskeyDispatch::Emit(EngineMsg::PasskeyGetRequested {
                                    slat_id: self.slat_id,
                                    request_id,
                                    origin,
                                    rp_id: payload.rp_id,
                                    challenge: payload.challenge,
                                    allow: payload.allow,
                                    user_verification: payload.user_verification,
                                    mediation: payload.mediation,
                                    has_unsupported_extensions: payload.has_unsupported_extensions,
                                }))
                            } else {
                                Some(PasskeyDispatch::Immediate {
                                    local_id: id,
                                    reply: PasskeyReplyPayload::Fallback,
                                })
                            }
                        }
                    }
                };

                match dispatch {
                    Some(PasskeyDispatch::Emit(out_msg)) => (self.emit)(out_msg),
                    Some(PasskeyDispatch::Immediate { local_id, reply }) => {
                        deliver_immediate_passkey_reply(
                            browser,
                            ctx_id,
                            local_id,
                            &reply,
                            &self.bridge_state,
                        );
                    }
                    None => {}
                }
                return;
            }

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

        let scoped_bind = serde_json::from_slice::<serde_json::Value>(
            &cdp_add_binding_for_world_command(6, PASSKEY_BINDING_NAME, PASSKEY_WORLD_NAME),
        )
        .unwrap();
        assert_eq!(scoped_bind["method"], "Runtime.addBinding");
        assert_eq!(
            scoped_bind["params"]["executionContextName"],
            PASSKEY_WORLD_NAME
        );

        let new_doc =
            serde_json::from_slice::<serde_json::Value>(&cdp_add_script_on_new_document_command(
                7,
                "console.log(1)",
                Some(PASSKEY_WORLD_NAME),
                true,
            ))
            .unwrap();
        assert_eq!(new_doc["method"], "Page.addScriptToEvaluateOnNewDocument");
        assert_eq!(new_doc["params"]["worldName"], PASSKEY_WORLD_NAME);
        assert_eq!(new_doc["params"]["runImmediately"], true);
    }

    #[test]
    fn verified_same_origin_enforces_ancestor_chain_and_js_reply_serialization() {
        let mut state = BridgeState::default();
        let sid = SlatId(9);
        state.set_frame_info(
            sid,
            "root".into(),
            None,
            "https://app.example.com/login".into(),
        );
        state.set_frame_info(
            sid,
            "child-same".into(),
            Some("root".into()),
            "https://app.example.com/embed".into(),
        );
        state.set_frame_info(
            sid,
            "child-cross".into(),
            Some("root".into()),
            "https://evil.example/frame".into(),
        );
        state.set_frame_info(
            sid,
            "grandchild-cross".into(),
            Some("child-cross".into()),
            "https://app.example.com/nested".into(),
        );

        assert_eq!(
            state.verified_same_origin(sid, "root", "https://app.example.com", ""),
            Some("https://app.example.com".to_string())
        );
        assert_eq!(
            state.verified_same_origin(sid, "child-same", "https://app.example.com", ""),
            Some("https://app.example.com".to_string())
        );
        assert_eq!(
            state.verified_same_origin(sid, "child-cross", "https://evil.example", ""),
            None
        );
        assert_eq!(
            state.verified_same_origin(sid, "grandchild-cross", "https://app.example.com", ""),
            None
        );

        let reply_js = js_deliver_passkey_reply(
            12,
            &PasskeyReplyPayload::Assertion(slat_ipc::PasskeyAssertionPayload {
                credential_id: "cred".into(),
                client_data_json: "cdj".into(),
                authenticator_data: "ad".into(),
                signature: "sig".into(),
                user_handle: "uh".into(),
            }),
        );
        assert!(reply_js.contains("__slatPasskeyDeliver"));
        assert!(reply_js.contains("\"id\":12"));
        assert!(reply_js.contains("\"credentialId\":\"cred\""));

        let fallback_js = js_deliver_passkey_reply(13, &PasskeyReplyPayload::Fallback);
        assert!(fallback_js.contains("\"fallback\":true"));

        // Verify default-world origins resolve before frame_urls commits and reject cross-origin.
        let mut early = BridgeState::default();
        let early_sid = SlatId(10);
        early.set_frame_default_origin(early_sid, "r".into(), "https://app.example.com".into());
        early.set_frame_parent(early_sid, "r".into(), None);
        assert_eq!(
            early.verified_same_origin(early_sid, "r", "", ""),
            Some("https://app.example.com".to_string())
        );
        early.set_frame_parent(early_sid, "c".into(), Some("r".into()));
        early.set_frame_default_origin(early_sid, "c".into(), "https://evil.example".into());
        assert_eq!(early.verified_same_origin(early_sid, "c", "", ""), None);
    }
}
