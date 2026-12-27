use slat_core::SlatId;
use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};
use url::{Host, Url};

#[derive(Debug, Clone, PartialEq, Eq)]
struct InFlightUpgrade {
    original_http_url: String,
    upgraded_https_url: String,
    host: String,
}

/// Session-scoped HTTPS-First navigation policy.
///
/// Upgrades `http://` main-frame navigations to `https://`, exempting local/private
/// development hosts and IP ranges. If an upgraded navigation fails before committing
/// (`on_load_error`), records a session-scoped HTTP fallback exception for that host and
/// returns the original `http://` URL.
#[derive(Debug, Default, Clone)]
pub struct HttpsFirstPolicy {
    in_flight: HashMap<SlatId, InFlightUpgrade>,
    fallback_hosts: HashSet<String>,
}

impl HttpsFirstPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates a main-frame navigation URL for `slat_id`.
    ///
    /// Returns `Some(upgraded_https_url)` if `raw_url` is an `http://` URL for a non-exempt
    /// host without a session fallback exception. Returns `None` if no upgrade applies.
    pub fn upgrade_main_frame(&mut self, slat_id: SlatId, raw_url: &str) -> Option<String> {
        let trimmed = raw_url.trim_matches(|c: char| c <= ' ');
        if trimmed.len() < 7 || !trimmed.as_bytes()[..7].eq_ignore_ascii_case(b"http://") {
            return None;
        }
        let parsed = Url::parse(raw_url).ok()?;
        if parsed.scheme() != "http" {
            return None;
        }
        if is_exempt_parsed(&parsed) {
            return None;
        }
        let host_key = normalized_host_key(&parsed)?;
        if self.fallback_hosts.contains(&host_key) {
            return None;
        }

        let mut upgraded = parsed;
        upgraded.set_scheme("https").ok()?;
        let upgraded_https_url = upgraded.to_string();

        self.in_flight.insert(
            slat_id,
            InFlightUpgrade {
                original_http_url: raw_url.to_string(),
                upgraded_https_url: upgraded_https_url.clone(),
                host: host_key,
            },
        );

        Some(upgraded_https_url)
    }

    /// Handles a main-frame load failure (`on_load_error`) for `slat_id`.
    ///
    /// If `slat_id` has an active in-flight HTTPS upgrade matching `failed_url` (an `https://`
    /// URL for the upgraded target or host), records a session-scoped HTTP fallback exception
    /// for that host, clears the in-flight entry, and returns the original `http://` URL.
    pub fn on_load_error(&mut self, slat_id: SlatId, failed_url: &str) -> Option<String> {
        let entry = self.in_flight.get(&slat_id)?;

        let matches_upgrade = match (
            Url::parse(failed_url),
            Url::parse(&entry.upgraded_https_url),
        ) {
            (Ok(failed), Ok(upgraded)) => {
                failed.scheme() == "https"
                    && (failed == upgraded
                        || normalized_host_key(&failed).as_deref() == Some(entry.host.as_str()))
            }
            _ => failed_url == entry.upgraded_https_url,
        };

        if !matches_upgrade {
            return None;
        }

        let entry = self.in_flight.remove(&slat_id)?;
        self.fallback_hosts.insert(entry.host);
        Some(entry.original_http_url)
    }

    /// Clears any in-flight upgrade state for `slat_id` once a navigation commits.
    pub fn on_load_committed(&mut self, slat_id: SlatId) {
        self.in_flight.remove(&slat_id);
    }

    /// Returns `true` if `slat_id` currently has an in-flight HTTPS upgrade.
    pub fn is_in_flight(&self, slat_id: SlatId) -> bool {
        self.in_flight.contains_key(&slat_id)
    }

    /// Returns `true` if `host` currently has a session-scoped HTTP fallback exception.
    pub fn is_fallback_host(&self, host: &str) -> bool {
        let key = normalize_host_str(host);
        self.fallback_hosts.contains(&key)
    }

    /// Returns `true` if `raw_url` targets an exempt local/private/development host or IP.
    pub fn is_exempt_url(raw_url: &str) -> bool {
        Url::parse(raw_url)
            .ok()
            .is_some_and(|parsed| is_exempt_parsed(&parsed))
    }
}

fn normalize_host_str(host: &str) -> String {
    host.trim().trim_end_matches('.').to_ascii_lowercase()
}

fn normalized_host_key(url: &Url) -> Option<String> {
    url.host_str().map(normalize_host_str)
}

fn is_exempt_parsed(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => is_exempt_domain(domain),
        Some(Host::Ipv4(ip)) => is_exempt_ipv4(ip),
        Some(Host::Ipv6(ip)) => is_exempt_ipv6(ip),
        None => true,
    }
}

fn is_exempt_domain(domain: &str) -> bool {
    let normalized = normalize_host_str(domain);
    normalized == "localhost" || normalized.ends_with(".localhost") || normalized.ends_with(".test")
}

const fn is_exempt_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_loopback() || ip.is_private() || ip.is_link_local()
}

const fn is_exempt_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() {
        return true;
    }
    let seg0 = ip.segments()[0];
    // fe80::/10 link-local
    let is_link_local = (seg0 & 0xffc0) == 0xfe80;
    // fc00::/7 unique local address (ULA)
    let is_ula = (seg0 & 0xfe00) == 0xfc00;
    if is_link_local || is_ula {
        return true;
    }
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_exempt_ipv4(mapped);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use tear_pbt::r#gen as pbt_gen;
    use tear_pbt::prelude::*;

    #[test]
    fn upgrades_public_http_and_falls_back_on_tls_error() {
        let mut policy = HttpsFirstPolicy::new();
        let slat = SlatId(1);

        let upgraded = policy
            .upgrade_main_frame(slat, "http://example.com/path?x=1")
            .expect("should upgrade public http URL");
        assert_eq!(upgraded, "https://example.com/path?x=1");
        assert!(policy.is_in_flight(slat));

        // Simulate TLS/connection failure on the upgraded HTTPS URL.
        let fallback = policy
            .on_load_error(slat, &upgraded)
            .expect("should return original http URL on TLS failure");
        assert_eq!(fallback, "http://example.com/path?x=1");
        assert!(!policy.is_in_flight(slat));
        assert!(policy.is_fallback_host("example.com"));

        // Subsequent navigations to the fallback host stay on http:// for this session.
        assert_eq!(
            policy.upgrade_main_frame(SlatId(2), "http://example.com/other"),
            None
        );
    }

    #[test]
    fn on_load_committed_clears_in_flight_without_fallback() {
        let mut policy = HttpsFirstPolicy::new();
        let slat = SlatId(7);

        let upgraded = policy
            .upgrade_main_frame(slat, "http://rust-lang.org")
            .unwrap();
        assert_eq!(upgraded, "https://rust-lang.org/");
        assert!(policy.is_in_flight(slat));

        policy.on_load_committed(slat);
        assert!(!policy.is_in_flight(slat));
        assert!(!policy.is_fallback_host("rust-lang.org"));

        // Subsequent load error after commit does not invent a fallback.
        assert_eq!(policy.on_load_error(slat, &upgraded), None);
    }

    #[test]
    fn exempts_local_dev_and_private_ranges() {
        let mut policy = HttpsFirstPolicy::new();
        let slat = SlatId(3);

        let exempt_urls = [
            "http://localhost:3000/app",
            "http://api.localhost:8080/",
            "http://myapp.test/login",
            "http://127.0.0.1:9000/",
            "http://[::1]:5173/",
            "http://10.0.0.1/",
            "http://172.16.0.1/",
            "http://172.31.255.254/",
            "http://192.168.1.100/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[fe80::1]/",
            "http://[fd12:3456:789a::1]/",
            "https://example.com/",
            "about:blank",
        ];

        for url in exempt_urls {
            assert_eq!(
                policy.upgrade_main_frame(slat, url),
                None,
                "expected {url} to be exempt or non-upgraded"
            );
        }

        // Non-RFC1918 172.15.x.x / 172.32.x.x should still upgrade.
        assert_eq!(
            policy.upgrade_main_frame(slat, "http://172.15.0.1/"),
            Some("https://172.15.0.1/".to_string())
        );
        assert_eq!(
            policy.upgrade_main_frame(slat, "http://172.32.0.1/"),
            Some("https://172.32.0.1/".to_string())
        );
    }

    #[test]
    fn pbt_exempt_private_and_local_hosts_never_upgrade() {
        let strategy = pbt_gen::one_of([
            pbt_gen::u8_range(0..=255).map(|d| format!("http://10.0.0.{d}/")),
            pbt_gen::u8_range(16..=31).map(|b| format!("http://172.{b}.42.1/")),
            pbt_gen::u8_range(0..=255).map(|d| format!("http://192.168.1.{d}/")),
            pbt_gen::u8_range(0..=255).map(|d| format!("http://169.254.1.{d}/")),
            pbt_gen::u16_range(1..=9999).map(|p| format!("http://localhost:{p}/")),
            pbt_gen::u16_range(1..=9999).map(|p| format!("http://svc{p}.localhost/")),
            pbt_gen::u16_range(1..=9999).map(|p| format!("http://app{p}.test/")),
            pbt_gen::u16_range(1..=9999).map(|p| format!("http://[::1]:{p}/")),
        ]);

        property(strategy, |_cx, url| {
            let mut policy = HttpsFirstPolicy::new();
            prop_assert!(policy.upgrade_main_frame(SlatId(1), &url).is_none());
        })
        .check();
    }

    #[test]
    fn pbt_public_domains_upgrade_and_fallback_round_trip() {
        let label = pbt_gen::string_of(pbt_gen::char_range('a'..='z'), 3..=10);
        let port = pbt_gen::option(pbt_gen::u16_range(1024..=9000));

        property(
            pbt_gen::tuple((label, port)),
            |_cx, (host_label, maybe_port)| {
                let raw_url = match maybe_port {
                    Some(p) => format!("http://{host_label}.example:{p}/page"),
                    None => format!("http://{host_label}.example/page"),
                };

                let mut policy = HttpsFirstPolicy::new();
                let slat = SlatId(42);

                let upgraded = policy.upgrade_main_frame(slat, &raw_url);
                prop_assert!(upgraded.is_some(), "expected upgrade for {raw_url}");
                let upgraded_url = upgraded.unwrap();
                prop_assert!(upgraded_url.starts_with("https://"));

                let fallback = policy.on_load_error(slat, &upgraded_url);
                prop_assert_eq!(fallback, Some(raw_url.clone()));
                prop_assert!(policy.upgrade_main_frame(slat, &raw_url).is_none());
            },
        )
        .check();
    }
}
