//! Request, popup, HTTPS-First, adblock, and frame-load policy handlers for `slat-engine`.

use crate::bridge::{BridgeState, MsgSink, install_isolated_world_for_frame};
use cef::*;
use slat_ipc::{EngineMsg, SlatId};
use slat_privacy::{AdBlocker, BlockDecision, HttpsFirstPolicy, ResourceType, SEC_GPC_HEADER};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Decision returned by [`RequestPolicyEngine::evaluate_before_browse`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseDecision {
    Allow,
    UpgradeToHttps(String),
    StripTrackingParams(String),
}

/// Decision returned by [`RequestPolicyEngine::evaluate_resource_load`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceDecision {
    Allow {
        gpc_header: (&'static str, &'static str),
        shield_enabled: bool,
    },
    Block {
        total_blocked: u64,
    },
}

/// Shared privacy policy engine coordinating `AdBlocker` and `HttpsFirstPolicy` across Slats.
pub struct RequestPolicyEngine {
    blocker: AdBlocker,
    https_first: HttpsFirstPolicy,
    disabled_shield_hosts: HashSet<String>,
    blocked_counts: HashMap<SlatId, u64>,
}

impl RequestPolicyEngine {
    pub fn new(blocker: AdBlocker) -> Self {
        Self {
            blocker,
            https_first: HttpsFirstPolicy::new(),
            disabled_shield_hosts: HashSet::new(),
            blocked_counts: HashMap::new(),
        }
    }

    pub fn reload_filters(&mut self, filter_dir: &Path) {
        let mut reloaded = AdBlocker::from_dir(filter_dir);
        reloaded.set_allowlisted_hosts(self.disabled_shield_hosts.iter().cloned());
        self.blocker = reloaded;
    }

    pub fn set_site_shield(&mut self, host: &str, enabled: bool) {
        let normalized = host.trim().to_ascii_lowercase();
        if normalized.is_empty() {
            return;
        }
        if enabled {
            self.disabled_shield_hosts.remove(&normalized);
            self.blocker.disallow_host(&normalized);
        } else {
            self.disabled_shield_hosts.insert(normalized.clone());
            self.blocker.allow_host(&normalized);
        }
    }

    pub fn is_shield_enabled_for_url(&self, raw_url: &str) -> bool {
        if self.disabled_shield_hosts.is_empty() {
            return true;
        }
        let Some(host_lower) = extract_lower_host_cow(raw_url) else {
            return true;
        };
        let host_str = host_lower.as_ref();
        if self.disabled_shield_hosts.contains(host_str) {
            return false;
        }
        for (idx, b) in host_str.bytes().enumerate() {
            if b == b'.' && self.disabled_shield_hosts.contains(&host_str[idx + 1..]) {
                return false;
            }
        }
        true
    }

    pub fn disabled_shield_hosts_csv(&self) -> String {
        let mut hosts: Vec<&str> = self
            .disabled_shield_hosts
            .iter()
            .map(String::as_str)
            .collect();
        hosts.sort_unstable();
        hosts.join(",")
    }

    pub fn evaluate_before_browse(
        &mut self,
        slat_id: SlatId,
        url: &str,
        is_main_frame: bool,
    ) -> BrowseDecision {
        if !is_main_frame {
            return BrowseDecision::Allow;
        }
        let shield_enabled = self.is_shield_enabled_for_url(url);
        let stripped = if shield_enabled {
            slat_privacy::strip_tracking_params(url)
        } else {
            None
        };
        let candidate = stripped.as_deref().unwrap_or(url);
        if let Some(upgraded) = self.https_first.upgrade_main_frame(slat_id, candidate) {
            BrowseDecision::UpgradeToHttps(upgraded)
        } else if let Some(cleaned) = stripped {
            BrowseDecision::StripTrackingParams(cleaned)
        } else {
            BrowseDecision::Allow
        }
    }

    pub fn evaluate_resource_load(
        &mut self,
        slat_id: SlatId,
        url: &str,
        source_url: &str,
        resource_type: ResourceType,
    ) -> ResourceDecision {
        let shield_enabled = self.is_shield_enabled_for_url(source_url);
        match self
            .blocker
            .check_request(url, source_url, resource_type, shield_enabled)
        {
            BlockDecision::Allow => ResourceDecision::Allow {
                gpc_header: SEC_GPC_HEADER,
                shield_enabled,
            },
            BlockDecision::Block { .. } => {
                let count = self.blocked_counts.entry(slat_id).or_insert(0);
                *count = count.saturating_add(1);
                ResourceDecision::Block {
                    total_blocked: *count,
                }
            }
        }
    }

    pub fn on_load_committed(&mut self, slat_id: SlatId) {
        self.https_first.on_load_committed(slat_id);
    }

    pub fn on_load_error(
        &mut self,
        slat_id: SlatId,
        failed_url: &str,
        is_main_frame: bool,
    ) -> Option<String> {
        if !is_main_frame {
            return None;
        }
        self.https_first.on_load_error(slat_id, failed_url)
    }

    pub fn cosmetic_css_for_url(&self, raw_url: &str) -> String {
        let shield_enabled = self.is_shield_enabled_for_url(raw_url);
        let resources = self
            .blocker
            .url_cosmetic_resources_for_shield(raw_url, shield_enabled);
        resources.stylesheet
    }

    pub fn remove_slat(&mut self, slat_id: SlatId) {
        self.blocked_counts.remove(&slat_id);
        self.https_first.on_load_committed(slat_id);
    }

    /// Evaluates whether a CEF popup should emit `SlatOpenRequested` so `slat-app` opens an
    /// adjacent Slat instead of an unmanaged Chromium popup window.
    pub fn evaluate_popup(
        source_slat_id: SlatId,
        target_url: &str,
        disposition: WindowOpenDisposition,
    ) -> Option<EngineMsg> {
        if target_url.is_empty() {
            return None;
        }
        let should_open_slat = disposition == WindowOpenDisposition::NEW_FOREGROUND_TAB
            || disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB
            || disposition == WindowOpenDisposition::NEW_POPUP
            || disposition == WindowOpenDisposition::NEW_WINDOW
            || disposition == WindowOpenDisposition::UNKNOWN;
        if should_open_slat {
            Some(EngineMsg::SlatOpenRequested {
                source_slat_id,
                url: target_url.to_string(),
            })
        } else {
            None
        }
    }
}

pub fn map_cef_resource_type(rt: cef::ResourceType) -> ResourceType {
    if rt == cef::ResourceType::MAIN_FRAME {
        ResourceType::Document
    } else if rt == cef::ResourceType::SUB_FRAME {
        ResourceType::Subdocument
    } else if rt == cef::ResourceType::SCRIPT {
        ResourceType::Script
    } else if rt == cef::ResourceType::STYLESHEET {
        ResourceType::Stylesheet
    } else if rt == cef::ResourceType::IMAGE {
        ResourceType::Image
    } else if rt == cef::ResourceType::FONT_RESOURCE {
        ResourceType::Font
    } else if rt == cef::ResourceType::MEDIA {
        ResourceType::Media
    } else if rt == cef::ResourceType::XHR {
        ResourceType::XmlHttpRequest
    } else {
        ResourceType::Other
    }
}

fn extract_lower_host_cow(raw_url: &str) -> Option<Cow<'_, str>> {
    let bytes = raw_url.as_bytes();
    let scheme_len = if bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://") {
        8
    } else if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://") {
        7
    } else {
        let parsed = url::Url::parse(raw_url).ok()?;
        return parsed
            .host_str()
            .map(|h| Cow::Owned(h.to_ascii_lowercase()));
    };

    let rest = &raw_url[scheme_len..];
    let rest_bytes = rest.as_bytes();
    let mut end = rest_bytes.len();
    let mut colon = None;
    let mut needs_fallback = false;
    let mut has_upper = false;
    for (i, &b) in rest_bytes.iter().enumerate() {
        match b {
            b'/' | b'?' | b'#' => {
                end = i;
                break;
            }
            b':' => {
                if colon.is_none() {
                    colon = Some(i);
                } else {
                    needs_fallback = true;
                    break;
                }
            }
            b'@' | b'[' | b']' | b'%' | b'\\' | 0..=0x20 | 0x7f..=u8::MAX => {
                needs_fallback = true;
                break;
            }
            b'A'..=b'Z' if colon.is_none() => {
                has_upper = true;
            }
            _ => {}
        }
    }

    if !needs_fallback {
        let host = &rest[..colon.unwrap_or(end)];
        if !host.is_empty() {
            return Some(if has_upper {
                Cow::Owned(host.to_ascii_lowercase())
            } else {
                Cow::Borrowed(host)
            });
        }
    }

    let parsed = url::Url::parse(raw_url).ok()?;
    parsed
        .host_str()
        .map(|h| Cow::Owned(h.to_ascii_lowercase()))
}

wrap_resource_request_handler! {
    pub struct SlatResourceRequestHandler {
        pub slat_id: SlatId,
        pub policy: Arc<Mutex<RequestPolicyEngine>>,
        pub emit: MsgSink,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let Some(request) = request else {
                return ReturnValue::CONTINUE;
            };
            let url = CefString::from(&request.url()).to_string();
            let source_url = frame
                .as_ref()
                .map(|f| CefString::from(&f.url()).to_string())
                .unwrap_or_else(|| CefString::from(&request.referrer_url()).to_string());
            let rtype = map_cef_resource_type(request.resource_type());

            let decision = {
                let mut guard = self.policy.lock().unwrap_or_else(|e| e.into_inner());
                guard.evaluate_resource_load(self.slat_id, &url, &source_url, rtype)
            };

            match decision {
                ResourceDecision::Allow {
                    gpc_header,
                    shield_enabled,
                } => {
                    if shield_enabled {
                        let ref_url = CefString::from(&request.referrer_url()).to_string();
                        if let Some(hardened) = slat_privacy::hardened_referrer(&url, &ref_url) {
                            let policy = if hardened.is_empty() {
                                ReferrerPolicy::NO_REFERRER
                            } else {
                                ReferrerPolicy::ORIGIN
                            };
                            let cef_ref = CefString::from(hardened.as_str());
                            request.set_referrer(Some(&cef_ref), policy);
                        }
                    }
                    let name = CefString::from(gpc_header.0);
                    let value = CefString::from(gpc_header.1);
                    request.set_header_by_name(Some(&name), Some(&value), 1);
                    ReturnValue::CONTINUE
                }
                ResourceDecision::Block { total_blocked } => {
                    (self.emit)(EngineMsg::SlatBlockedCount {
                        slat_id: self.slat_id,
                        total_blocked,
                    });
                    ReturnValue::CANCEL
                }
            }
        }
    }
}

wrap_request_handler! {
    pub struct SlatRequestHandler {
        pub slat_id: SlatId,
        pub policy: Arc<Mutex<RequestPolicyEngine>>,
        pub emit: MsgSink,
        pub resource_handler: ResourceRequestHandler,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let Some(frame) = frame else {
                return 0;
            };
            let Some(request) = request else {
                return 0;
            };
            let is_main = frame.is_main() != 0;
            let req_url = CefString::from(&request.url()).to_string();
            let decision = {
                let mut guard = self.policy.lock().unwrap_or_else(|e| e.into_inner());
                guard.evaluate_before_browse(self.slat_id, &req_url, is_main)
            };
            match decision {
                BrowseDecision::Allow => 0,
                BrowseDecision::UpgradeToHttps(target_url)
                | BrowseDecision::StripTrackingParams(target_url) => {
                    let target = CefString::from(target_url.as_str());
                    frame.load_url(Some(&target));
                    1
                }
            }
        }

        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(self.resource_handler.clone())
        }

        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            _status: TerminationStatus,
            _error_code: ::std::os::raw::c_int,
            _error_string: Option<&CefString>,
        ) {
            (self.emit)(EngineMsg::SlatCrashed {
                slat_id: self.slat_id,
            });
        }
    }
}

/// Callback invoked when CEF finishes creating a `Browser` for a Slat.
pub type BrowserCreatedCallback = Arc<dyn Fn(SlatId, Browser) + Send + Sync>;

wrap_life_span_handler! {
    pub struct SlatLifeSpanHandler {
        pub slat_id: SlatId,
        pub emit: MsgSink,
        pub on_created: BrowserCreatedCallback,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            if let Some(url) = target_url
                && let Some(msg) = RequestPolicyEngine::evaluate_popup(
                    self.slat_id,
                    &url.to_string(),
                    target_disposition,
                )
            {
                (self.emit)(msg);
            }
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                (self.on_created)(self.slat_id, browser.clone());
            }
        }
    }
}

wrap_load_handler! {
    pub struct SlatLoadHandler {
        pub slat_id: SlatId,
        pub policy: Arc<Mutex<RequestPolicyEngine>>,
        pub bridge_state: Arc<Mutex<BridgeState>>,
        pub emit: MsgSink,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: ::std::os::raw::c_int,
            can_go_back: ::std::os::raw::c_int,
            can_go_forward: ::std::os::raw::c_int,
        ) {
            let url = browser
                .and_then(|b| b.main_frame())
                .map(|f| CefString::from(&f.url()).to_string())
                .unwrap_or_default();
            (self.emit)(EngineMsg::SlatMeta {
                slat_id: self.slat_id,
                url,
                title: String::new(),
                is_loading: is_loading != 0,
                can_go_back: can_go_back != 0,
                can_go_forward: can_go_forward != 0,
            });
        }

        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: ::std::os::raw::c_int,
        ) {
            let (Some(browser), Some(frame)) = (browser, frame) else {
                return;
            };
            let is_main = frame.is_main() != 0;
            let frame_id = CefString::from(&frame.identifier()).to_string();
            let frame_url = CefString::from(&frame.url()).to_string();

            let cosmetic_css = {
                let mut guard = self.policy.lock().unwrap_or_else(|e| e.into_inner());
                if is_main {
                    guard.on_load_committed(self.slat_id);
                }
                guard.cosmetic_css_for_url(&frame_url)
            };

            install_isolated_world_for_frame(
                browser,
                self.slat_id,
                &frame_id,
                is_main,
                cosmetic_css,
                &self.bridge_state,
            );
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _error_code: Errorcode,
            _error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let Some(frame) = frame else {
                return;
            };
            let Some(failed_url) = failed_url else {
                return;
            };
            let is_main = frame.is_main() != 0;
            let fallback = {
                let mut guard = self.policy.lock().unwrap_or_else(|e| e.into_inner());
                guard.on_load_error(self.slat_id, &failed_url.to_string(), is_main)
            };
            if let Some(http_url) = fallback {
                let target = CefString::from(http_url.as_str());
                frame.load_url(Some(&target));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_policy_delegates_https_first_adblock_shield_and_popups() {
        let blocker = AdBlocker::from_rules(["||ads.example.com^"]);
        let mut engine = RequestPolicyEngine::new(blocker);
        let sid = SlatId(3);

        // HTTPS-First upgrade + fallback on error.
        assert_eq!(
            engine.evaluate_before_browse(sid, "http://example.com/news", true),
            BrowseDecision::UpgradeToHttps("https://example.com/news".to_string())
        );
        assert_eq!(
            engine.on_load_error(sid, "https://example.com/news", true),
            Some("http://example.com/news".to_string())
        );

        // Subresource ad blocking + counter increment + Sec-GPC header.
        assert_eq!(
            engine.evaluate_resource_load(
                sid,
                "https://ads.example.com/tracker.js",
                "https://news.example.org/",
                ResourceType::Script
            ),
            ResourceDecision::Block { total_blocked: 1 }
        );
        assert_eq!(
            engine.evaluate_resource_load(
                sid,
                "https://news.example.org/app.js",
                "https://news.example.org/",
                ResourceType::Script
            ),
            ResourceDecision::Allow {
                gpc_header: ("Sec-GPC", "1"),
                shield_enabled: true,
            }
        );

        // Per-site shield disablement allows previously blocked subresources.
        engine.set_site_shield("news.example.org", false);
        assert_eq!(
            engine.evaluate_resource_load(
                sid,
                "https://ads.example.com/tracker.js",
                "https://news.example.org/",
                ResourceType::Script
            ),
            ResourceDecision::Allow {
                gpc_header: ("Sec-GPC", "1"),
                shield_enabled: false,
            }
        );

        // Tracking parameter stripping respects Shield toggle.
        assert_eq!(
            engine.evaluate_before_browse(
                sid,
                "https://docs.rs/slat?utm_source=test&q=1#top",
                true
            ),
            BrowseDecision::StripTrackingParams("https://docs.rs/slat?q=1#top".to_string())
        );
        assert_eq!(
            engine.evaluate_before_browse(sid, "http://public.org/a?fbclid=xyz&keep=2", true),
            BrowseDecision::UpgradeToHttps("https://public.org/a?keep=2".to_string())
        );

        // Popup disposition emits SlatOpenRequested.
        let popup = RequestPolicyEngine::evaluate_popup(
            sid,
            "https://docs.rs/slat",
            WindowOpenDisposition::NEW_FOREGROUND_TAB,
        );
        assert_eq!(
            popup,
            Some(EngineMsg::SlatOpenRequested {
                source_slat_id: sid,
                url: "https://docs.rs/slat".to_string(),
            })
        );
    }

    #[test]
    fn shield_host_matching_respects_subdomain_boundaries() {
        let mut engine = RequestPolicyEngine::new(AdBlocker::with_baseline());
        assert!(engine.is_shield_enabled_for_url("https://example.org/page"));

        engine.set_site_shield("example.org", false);
        assert!(!engine.is_shield_enabled_for_url("https://example.org/page"));
        assert!(!engine.is_shield_enabled_for_url("HTTPS://SUB.Example.ORG:8443/a"));
        assert!(!engine.is_shield_enabled_for_url("https://a.b.example.org/"));
        assert!(engine.is_shield_enabled_for_url("https://notexample.org/"));
        assert!(engine.is_shield_enabled_for_url("about:blank"));
    }
}
