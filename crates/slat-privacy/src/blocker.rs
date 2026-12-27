use adblock::Engine;
use adblock::lists::{FilterFormat, FilterSet, ParseOptions};
use adblock::request::Request;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use thiserror::Error;
use url::Url;

const DEFAULT_SNAPSHOT_NAME: &str = "filters.dat";

/// Minimal offline baseline ruleset used when no `.dat` snapshot or `.txt` filter lists exist
/// on disk. Zero network traffic is performed at startup.
const BASELINE_FILTER_RULES: &[&str] = &[
    "! Slat built-in minimal privacy baseline",
    "||doubleclick.net^",
    "||googlesyndication.com^",
    "||googleadservices.com^",
    "||adservice.google.com^",
    "||google-analytics.com^",
    "||googletagmanager.com^",
    "||connect.facebook.net^$third-party",
    "||pixel.facebook.com^",
    "||bat.bing.com^",
    "||analytics.tiktok.com^",
    "||analytics.twitter.com^",
    "||ads-twitter.com^",
    "||scorecardresearch.com^",
    "||quantserve.com^",
    "||outbrain.com^$third-party",
    "||taboola.com^$third-party",
    "||criteo.com^$third-party",
    "||pubmatic.com^$third-party",
    "||rubiconproject.com^$third-party",
    "||openx.net^$third-party",
    "||adnxs.com^$third-party",
    "||amazon-adsystem.com^$third-party",
    "||hotjar.com^$third-party",
    "||demdex.net^",
    "||omtrdc.net^",
    "##.ad-banner",
    "##.advertisement",
    "##.ad-slot",
    "##[data-ad-slot]",
    "##.sponsored-content",
];

/// Errors produced by filter list loading or snapshot serialization.
#[derive(Debug, Error)]
pub enum PrivacyError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to deserialize filter snapshot")]
    SnapshotDeserialize,
    #[error("no filter list files (.txt) found in {0}")]
    NoFilterLists(PathBuf),
}

/// Network resource classification mapped to `adblock::request::Request`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ResourceType {
    Document,
    Subdocument,
    Stylesheet,
    Script,
    Image,
    Font,
    Object,
    XmlHttpRequest,
    Ping,
    Beacon,
    CspReport,
    Media,
    WebSocket,
    Other,
}

impl ResourceType {
    /// Returns the content-policy token expected by `adblock::request::Request::new`.
    pub const fn as_adblock_str(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Subdocument => "subdocument",
            Self::Stylesheet => "stylesheet",
            Self::Script => "script",
            Self::Image => "image",
            Self::Font => "font",
            Self::Object => "object",
            Self::XmlHttpRequest => "xhr",
            Self::Ping => "ping",
            Self::Beacon => "beacon",
            Self::CspReport => "csp_report",
            Self::Media => "media",
            Self::WebSocket => "websocket",
            Self::Other => "other",
        }
    }
}

/// Decision returned by [`AdBlocker::check_request`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockDecision {
    Allow,
    Block { rule: Option<String> },
}

impl BlockDecision {
    pub fn is_blocked(&self) -> bool {
        matches!(self, Self::Block { .. })
    }
}

/// Cosmetic filtering outputs ready for isolated-world DOM injection.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CosmeticResources {
    pub hide_selectors: Vec<String>,
    pub stylesheet: String,
    pub exceptions: Vec<String>,
    pub procedural_actions: Vec<String>,
    pub injected_script: String,
    pub generichide: bool,
}

/// Returns the default local filter directory:
/// `$SLAT_FILTER_DIR` if set and non-empty, otherwise `$HOME/Library/Application Support/slat/filters`.
pub fn default_filter_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SLAT_FILTER_DIR")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/slat/filters"))
}

/// Compiles all `.txt` filter lists in `filter_dir` into a binary `.dat` snapshot at `output_path`.
/// Returns the number of bytes written.
pub fn compile_snapshot(filter_dir: &Path, output_path: &Path) -> Result<usize, PrivacyError> {
    let txt_paths = collect_sorted_files(filter_dir, "txt")?;
    if txt_paths.is_empty() {
        return Err(PrivacyError::NoFilterLists(filter_dir.to_path_buf()));
    }

    let mut filter_set = FilterSet::new(false);
    for path in txt_paths {
        let contents = std::fs::read_to_string(&path)?;
        let opts = parse_options_for_path(&path);
        filter_set.add_filter_list(&contents, opts);
    }

    let engine = Engine::from_filter_set(filter_set, true);
    let bytes = engine.serialize();
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output_path, &bytes)?;
    Ok(bytes.len())
}

/// Request-layer ad/tracker blocker backed by `adblock::Engine` (`adblock-rust`).
pub struct AdBlocker {
    engine: Engine,
    allowlisted_hosts: HashSet<String>,
}

impl Default for AdBlocker {
    fn default() -> Self {
        Self::new()
    }
}

impl AdBlocker {
    /// Loads filters from [`default_filter_dir`] (`.dat` snapshot, then `.txt` lists),
    /// falling back to the built-in minimal baseline ruleset with zero network traffic.
    pub fn new() -> Self {
        match default_filter_dir() {
            Some(dir) => Self::from_dir(&dir),
            None => Self::with_baseline(),
        }
    }

    /// Constructs an `AdBlocker` from the built-in minimal baseline ruleset only.
    pub fn with_baseline() -> Self {
        Self::from_rules(BASELINE_FILTER_RULES.iter().copied())
    }

    /// Loads from `filter_dir`: prefers a `.dat` snapshot (`filters.dat` first, then any `.dat`),
    /// then `.txt` filter lists sorted by filename, falling back to the baseline ruleset.
    pub fn from_dir(filter_dir: &Path) -> Self {
        if let Some(blocker) = Self::try_load_snapshot_from_dir(filter_dir) {
            return blocker;
        }
        if let Some(blocker) = Self::try_load_txt_from_dir(filter_dir) {
            return blocker;
        }
        Self::with_baseline()
    }

    /// Deserializes a precompiled `.dat` snapshot from memory.
    pub fn from_snapshot_bytes(bytes: &[u8]) -> Result<Self, PrivacyError> {
        let mut engine = Engine::default();
        engine
            .deserialize(bytes)
            .map_err(|_| PrivacyError::SnapshotDeserialize)?;
        Ok(Self {
            engine,
            allowlisted_hosts: HashSet::new(),
        })
    }

    /// Deserializes a precompiled `.dat` snapshot file from disk.
    pub fn from_snapshot_file(path: &Path) -> Result<Self, PrivacyError> {
        let bytes = std::fs::read(path)?;
        Self::from_snapshot_bytes(&bytes)
    }

    /// Builds an `AdBlocker` from one or more raw filter list strings.
    pub fn from_filter_lists<'a>(lists: impl IntoIterator<Item = &'a str>) -> Self {
        let mut filter_set = FilterSet::new(true);
        let opts = ParseOptions::default();
        for list in lists {
            filter_set.add_filter_list(list, opts);
        }
        Self {
            engine: Engine::from_filter_set(filter_set, true),
            allowlisted_hosts: HashSet::new(),
        }
    }

    /// Builds an `AdBlocker` from individual filter rule lines.
    pub fn from_rules(rules: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        let mut filter_set = FilterSet::new(true);
        filter_set.add_filters(rules, ParseOptions::default());
        Self {
            engine: Engine::from_filter_set(filter_set, true),
            allowlisted_hosts: HashSet::new(),
        }
    }

    /// Serializes the active `adblock::Engine` into a `.dat` snapshot.
    pub fn serialize_snapshot(&self) -> Vec<u8> {
        self.engine.serialize()
    }

    /// Adds a host to the per-site shield allowlist (disables blocking for pages on this host).
    pub fn allow_host(&mut self, host: &str) {
        let normalized = normalize_host(host);
        if !normalized.is_empty() {
            self.allowlisted_hosts.insert(normalized);
        }
    }

    /// Removes a host from the per-site shield allowlist.
    pub fn disallow_host(&mut self, host: &str) {
        let normalized = normalize_host(host);
        self.allowlisted_hosts.remove(&normalized);
    }

    /// Returns `true` if `host` is currently in the shield allowlist.
    pub fn is_host_allowlisted(&self, host: &str) -> bool {
        let normalized = normalize_host(host);
        self.allowlisted_hosts.contains(&normalized)
    }

    /// Replaces the entire per-site shield allowlist.
    pub fn set_allowlisted_hosts(&mut self, hosts: impl IntoIterator<Item = String>) {
        self.allowlisted_hosts = hosts
            .into_iter()
            .map(|h| normalize_host(&h))
            .filter(|h| !h.is_empty())
            .collect();
    }

    /// Evaluates whether `url` requested by `source_url` as `resource_type` should be blocked.
    ///
    /// Returns [`BlockDecision::Allow`] immediately if `shield_enabled` is `false` or if the
    /// initiating page's host is on the shield allowlist.
    pub fn check_request(
        &self,
        url: &str,
        source_url: &str,
        resource_type: ResourceType,
        shield_enabled: bool,
    ) -> BlockDecision {
        if !shield_enabled {
            return BlockDecision::Allow;
        }

        let effective_source = if source_url.is_empty() {
            url
        } else {
            source_url
        };

        if !self.allowlisted_hosts.is_empty()
            && let Some(host) = extract_normalized_host_cow(effective_source)
            && self.allowlisted_hosts.contains(host.as_ref())
        {
            return BlockDecision::Allow;
        }

        let Ok(request) = Request::new(url, effective_source, resource_type.as_adblock_str())
        else {
            return BlockDecision::Allow;
        };

        let result = self.engine.check_network_request(&request);
        if result.matched {
            BlockDecision::Block {
                rule: result.filter,
            }
        } else {
            BlockDecision::Allow
        }
    }

    /// Returns cosmetic hiding selectors and a combined CSS stylesheet for `url`.
    /// Returns an empty [`CosmeticResources`] if `url`'s host is allowlisted.
    pub fn url_cosmetic_resources(&self, url: &str) -> CosmeticResources {
        self.url_cosmetic_resources_for_shield(url, true)
    }

    /// Returns cosmetic hiding resources for `url`, respecting `shield_enabled` and host allowlists.
    pub fn url_cosmetic_resources_for_shield(
        &self,
        url: &str,
        shield_enabled: bool,
    ) -> CosmeticResources {
        if !shield_enabled {
            return CosmeticResources::default();
        }
        if !self.allowlisted_hosts.is_empty()
            && let Some(host) = extract_normalized_host_cow(url)
            && self.allowlisted_hosts.contains(host.as_ref())
        {
            return CosmeticResources::default();
        }

        let specific = self.engine.url_cosmetic_resources(url);
        let mut hide_selectors: Vec<String> = specific.hide_selectors.into_iter().collect();
        hide_selectors.sort();

        let mut exceptions: Vec<String> = specific.exceptions.into_iter().collect();
        exceptions.sort();

        let mut procedural_actions: Vec<String> = specific.procedural_actions.into_iter().collect();
        procedural_actions.sort();

        let stylesheet = build_stylesheet(&hide_selectors);

        CosmeticResources {
            hide_selectors,
            stylesheet,
            exceptions,
            procedural_actions,
            injected_script: specific.injected_script,
            generichide: specific.generichide,
        }
    }

    /// Resolves generic class/id cosmetic hiding selectors for DOM classes and ids observed on a
    /// page, excluding any selectors listed in `exceptions` (from [`CosmeticResources::exceptions`]).
    pub fn hidden_class_id_selectors(
        &self,
        classes: impl IntoIterator<Item = impl AsRef<str>>,
        ids: impl IntoIterator<Item = impl AsRef<str>>,
        exceptions: &[String],
    ) -> Vec<String> {
        let exception_set: HashSet<String> = exceptions.iter().cloned().collect();
        let mut selectors = self
            .engine
            .hidden_class_id_selectors(classes, ids, &exception_set);
        selectors.sort();
        selectors
    }

    /// Formats a slice of CSS hiding selectors into a combined stylesheet string.
    pub fn format_hide_stylesheet(selectors: &[String]) -> String {
        build_stylesheet(selectors)
    }

    fn try_load_snapshot_from_dir(filter_dir: &Path) -> Option<Self> {
        let preferred = filter_dir.join(DEFAULT_SNAPSHOT_NAME);
        if preferred.is_file()
            && let Ok(blocker) = Self::from_snapshot_file(&preferred)
        {
            return Some(blocker);
        }

        let dat_files = collect_sorted_files(filter_dir, "dat").ok()?;
        for path in dat_files {
            if let Ok(blocker) = Self::from_snapshot_file(&path) {
                return Some(blocker);
            }
        }
        None
    }

    fn try_load_txt_from_dir(filter_dir: &Path) -> Option<Self> {
        let txt_files = collect_sorted_files(filter_dir, "txt").ok()?;
        if txt_files.is_empty() {
            return None;
        }

        let mut filter_set = FilterSet::new(true);
        let mut loaded_any = false;
        for path in txt_files {
            if let Ok(contents) = std::fs::read_to_string(&path) {
                filter_set.add_filter_list(&contents, parse_options_for_path(&path));
                loaded_any = true;
            }
        }

        if !loaded_any {
            return None;
        }

        Some(Self {
            engine: Engine::from_filter_set(filter_set, true),
            allowlisted_hosts: HashSet::new(),
        })
    }
}

fn collect_sorted_files(dir: &Path, extension: &str) -> Result<Vec<PathBuf>, std::io::Error> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some(extension) {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

fn parse_options_for_path(path: &Path) -> ParseOptions {
    let is_hosts = path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|stem| stem.to_ascii_lowercase().contains("hosts"));
    ParseOptions {
        format: if is_hosts {
            FilterFormat::Hosts
        } else {
            FilterFormat::Standard
        },
        ..ParseOptions::default()
    }
}

fn normalize_host(host: &str) -> String {
    host.trim().trim_end_matches('.').to_ascii_lowercase()
}

fn extract_normalized_host_cow(raw_url: &str) -> Option<Cow<'_, str>> {
    let bytes = raw_url.as_bytes();
    let scheme_len = if bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://") {
        8
    } else if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://") {
        7
    } else {
        let parsed = Url::parse(raw_url).ok()?;
        return parsed.host_str().map(|h| Cow::Owned(normalize_host(h)));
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
        let host_end = colon.unwrap_or(end);
        let host = &rest[..host_end];
        if !host.is_empty() && !host.ends_with('.') {
            if !has_upper {
                return Some(Cow::Borrowed(host));
            }
            return Some(Cow::Owned(host.to_ascii_lowercase()));
        }
    }

    let parsed = Url::parse(raw_url).ok()?;
    parsed.host_str().map(|h| Cow::Owned(normalize_host(h)))
}

fn build_stylesheet(selectors: &[String]) -> String {
    if selectors.is_empty() {
        return String::new();
    }
    const SUFFIX: &str = " { display: none !important; }";
    let cap: usize = selectors
        .iter()
        .map(|s| s.len() + SUFFIX.len() + 1)
        .sum::<usize>();
    let mut out = String::with_capacity(cap);
    for (idx, selector) in selectors.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(selector);
        out.push_str(SUFFIX);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_known_ads_allows_first_party_and_respects_shield() {
        let mut blocker = AdBlocker::with_baseline();

        let ad = blocker.check_request(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://example.com/article",
            ResourceType::Script,
            true,
        );
        assert!(ad.is_blocked());
        assert!(matches!(ad, BlockDecision::Block { rule: Some(_) }));

        let first_party = blocker.check_request(
            "https://example.com/assets/app.js",
            "https://example.com/article",
            ResourceType::Script,
            true,
        );
        assert_eq!(first_party, BlockDecision::Allow);

        // Shield disabled on this Slat allows the request.
        let shield_off = blocker.check_request(
            "https://www.google-analytics.com/analytics.js",
            "https://example.com/article",
            ResourceType::Script,
            false,
        );
        assert_eq!(shield_off, BlockDecision::Allow);

        // Per-host shield allowlist bypasses blocking even when shield_enabled=true.
        blocker.allow_host("example.com");
        assert!(blocker.is_host_allowlisted("Example.COM"));
        let allowlisted = blocker.check_request(
            "https://www.google-analytics.com/analytics.js",
            "https://example.com/article",
            ResourceType::Script,
            true,
        );
        assert_eq!(allowlisted, BlockDecision::Allow);

        blocker.disallow_host("example.com");
        let reblocked = blocker.check_request(
            "https://www.google-analytics.com/analytics.js",
            "https://example.com/article",
            ResourceType::Script,
            true,
        );
        assert!(reblocked.is_blocked());
    }

    #[test]
    fn emits_cosmetic_css_selectors_and_stylesheet() {
        let mut blocker = AdBlocker::from_rules([
            "example.com##.sponsored-box",
            "##[data-ad-slot]",
            "##.ad-banner",
            "example.com#@#[data-ad-slot]",
            "example.com#@#.ad-banner",
        ]);

        let res = blocker.url_cosmetic_resources("https://example.com/news");
        assert!(res.hide_selectors.iter().any(|s| s == ".sponsored-box"));
        assert!(!res.hide_selectors.iter().any(|s| s == "[data-ad-slot]"));
        assert!(res.exceptions.iter().any(|s| s == ".ad-banner"));
        assert!(
            res.stylesheet
                .contains(".sponsored-box { display: none !important; }")
        );

        // Class/ID generic rule respects exception on example.com, applies elsewhere.
        let example_class_hits =
            blocker.hidden_class_id_selectors(["ad-banner"], ["main"], &res.exceptions);
        assert!(example_class_hits.is_empty());

        let other_res = blocker.url_cosmetic_resources("https://other.org/");
        assert!(
            other_res
                .hide_selectors
                .iter()
                .any(|s| s == "[data-ad-slot]")
        );
        assert!(
            other_res
                .stylesheet
                .contains("[data-ad-slot] { display: none !important; }")
        );
        let other_class_hits =
            blocker.hidden_class_id_selectors(["ad-banner"], ["main"], &other_res.exceptions);
        assert_eq!(other_class_hits, vec![".ad-banner".to_string()]);
        assert_eq!(
            AdBlocker::format_hide_stylesheet(&other_class_hits),
            ".ad-banner { display: none !important; }"
        );

        blocker.allow_host("example.com");
        let allowlisted = blocker.url_cosmetic_resources("https://example.com/news");
        assert!(allowlisted.hide_selectors.is_empty());
        assert!(allowlisted.stylesheet.is_empty());
    }

    #[test]
    fn loads_txt_lists_and_compiles_dat_snapshots_offline() {
        let dir = tempfile::tempdir().unwrap();
        let txt_path = dir.path().join("custom.txt");
        std::fs::write(
            &txt_path,
            "||tracker.invalid^$third-party\n##[data-promo-bar]\n",
        )
        .unwrap();

        let txt_blocker = AdBlocker::from_dir(dir.path());
        assert!(
            txt_blocker
                .check_request(
                    "https://tracker.invalid/pixel.gif",
                    "https://site.example/",
                    ResourceType::Image,
                    true,
                )
                .is_blocked()
        );

        let dat_path = dir.path().join("filters.dat");
        let written = compile_snapshot(dir.path(), &dat_path).unwrap();
        assert!(written > 0);
        assert!(dat_path.is_file());

        // Remove .txt to prove `from_dir` loads directly from `.dat`.
        std::fs::remove_file(&txt_path).unwrap();
        let dat_blocker = AdBlocker::from_dir(dir.path());
        assert!(
            dat_blocker
                .check_request(
                    "https://tracker.invalid/pixel.gif",
                    "https://site.example/",
                    ResourceType::Image,
                    true,
                )
                .is_blocked()
        );
        let cosmetic = dat_blocker.url_cosmetic_resources("https://site.example/");
        assert!(
            cosmetic
                .hide_selectors
                .iter()
                .any(|s| s == "[data-promo-bar]")
        );
    }

    #[test]
    fn corrupt_snapshot_returns_error_and_from_dir_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let bad_dat = dir.path().join("filters.dat");
        std::fs::write(&bad_dat, b"not a valid adblock dat file").unwrap();

        assert!(matches!(
            AdBlocker::from_snapshot_file(&bad_dat),
            Err(PrivacyError::SnapshotDeserialize)
        ));

        // Corrupt `.dat` with no `.txt` falls back cleanly to baseline ruleset.
        let blocker = AdBlocker::from_dir(dir.path());
        assert!(
            blocker
                .check_request(
                    "https://doubleclick.net/ad.js",
                    "https://example.com/",
                    ResourceType::Script,
                    true,
                )
                .is_blocked()
        );
    }
}
