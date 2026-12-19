//! Origin eligibility guard mirroring Deadbolt's autofill security rules.
//!
//! Deadbolt only autofills or saves credentials on `https://` origins with a
//! valid host, plus `http://` strictly on local development hosts
//! (`localhost`, `127.0.0.1`, `*.localhost`, and `*.test`). Plain remote
//! `http://`, `file:`, `data:`, `about:`, `javascript:`, `blob:`, and opaque
//! (`null`) origins are rejected.

use url::{Host, Origin, Url};

use crate::types::DeadboltError;

/// Returns `true` if `origin` satisfies Deadbolt's autofill eligibility rules.
pub fn is_eligible_origin(origin: &str) -> bool {
    normalize_eligible_origin(origin).is_ok()
}

/// Validates `origin` against Deadbolt's eligibility rules and returns its
/// canonical ASCII Web Origin (`scheme://host[:port]`).
pub fn normalize_eligible_origin(origin: &str) -> Result<String, DeadboltError> {
    let url = parse_eligible_url(origin)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(DeadboltError::IneligibleOrigin {
            origin: origin.to_owned(),
        });
    }
    Ok(url.origin().ascii_serialization())
}

/// Validates a full page URL (e.g. for `save_login`) against Deadbolt's
/// scheme and host eligibility rules, preserving path/query while trimming
/// surrounding whitespace.
pub fn validate_eligible_url(raw_url: &str) -> Result<String, DeadboltError> {
    let trimmed = raw_url.trim();
    let _ = parse_eligible_url(trimmed)?;
    Ok(trimmed.to_owned())
}

fn parse_eligible_url(raw: &str) -> Result<Url, DeadboltError> {
    let err = || DeadboltError::IneligibleOrigin {
        origin: raw.to_owned(),
    };
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("null")
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(err());
    }

    let url = Url::parse(trimmed).map_err(|_| err())?;
    if !matches!(url.origin(), Origin::Tuple(..)) {
        return Err(err());
    }

    let host = match url.host() {
        Some(Host::Domain(domain)) => {
            let lower = domain.to_ascii_lowercase();
            let bare = lower.strip_suffix('.').unwrap_or(&lower);
            if bare.is_empty() || bare.starts_with('.') || bare.contains("..") {
                return Err(err());
            }
            lower
        }
        Some(Host::Ipv4(addr)) => addr.to_string(),
        Some(Host::Ipv6(addr)) => format!("[{addr}]"),
        None => return Err(err()),
    };

    let bare = host.strip_suffix('.').unwrap_or(&host);
    match url.scheme() {
        "https" => Ok(url),
        "http" if is_local_http_host(bare) => Ok(url),
        _ => Err(err()),
    }
}

fn is_local_http_host(bare_host: &str) -> bool {
    if bare_host == "localhost" || bare_host == "127.0.0.1" {
        return true;
    }
    has_nonempty_subdomain_prefix(bare_host, ".localhost")
        || has_nonempty_subdomain_prefix(bare_host, ".test")
}

fn has_nonempty_subdomain_prefix(host: &str, suffix: &str) -> bool {
    match host.strip_suffix(suffix) {
        Some(prefix) => !prefix.is_empty() && !prefix.starts_with('.') && !prefix.ends_with('.'),
        None => false,
    }
}

/// Checks whether a saved login URL matches the site of an eligible `origin`
/// (exact host or subdomain relationship on matching local/remote scopes).
/// Used by [`crate::mock::MockDeadboltBackend`].
pub(crate) fn url_matches_origin(saved_url: &str, canonical_origin: &str) -> bool {
    let Ok(origin_url) = Url::parse(canonical_origin) else {
        return false;
    };
    let Some(origin_host) = normalized_host(&origin_url) else {
        return false;
    };

    let trimmed = saved_url.trim();
    let parsed_saved = if trimmed.contains("://") {
        Url::parse(trimmed).ok()
    } else {
        Url::parse(&format!("https://{trimmed}")).ok()
    };
    let Some(saved) = parsed_saved else {
        return false;
    };
    let Some(saved_host) = normalized_host(&saved) else {
        return false;
    };

    origin_host == saved_host
        || is_subdomain(&origin_host, &saved_host)
        || is_subdomain(&saved_host, &origin_host)
}

fn normalized_host(url: &Url) -> Option<String> {
    let host = url.host_str()?.to_ascii_lowercase();
    let bare = host.strip_suffix('.').unwrap_or(&host);
    (!bare.is_empty()).then(|| bare.to_owned())
}

fn is_subdomain(host: &str, parent: &str) -> bool {
    host.strip_suffix(parent)
        .is_some_and(|prefix| prefix.ends_with('.') && prefix.len() > 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_https_and_local_http_origins() {
        let allowed = [
            ("https://example.com", "https://example.com"),
            ("https://GitHub.com/login", "https://github.com"),
            (
                "https://app.example.com:8443",
                "https://app.example.com:8443",
            ),
            ("https://localhost:3000", "https://localhost:3000"),
            ("https://127.0.0.1:8443", "https://127.0.0.1:8443"),
            ("https://[::1]:8443", "https://[::1]:8443"),
            ("http://localhost", "http://localhost"),
            ("http://localhost:3000", "http://localhost:3000"),
            ("http://127.0.0.1", "http://127.0.0.1"),
            ("http://127.0.0.1:8080/callback", "http://127.0.0.1:8080"),
            ("http://app.localhost", "http://app.localhost"),
            (
                "http://sub.app.localhost:5173",
                "http://sub.app.localhost:5173",
            ),
            ("http://app.test", "http://app.test"),
            ("http://api.app.test:4000", "http://api.app.test:4000"),
        ];

        for (input, expected) in allowed {
            assert!(is_eligible_origin(input), "expected allowed: {input}");
            assert_eq!(
                normalize_eligible_origin(input).unwrap(),
                expected,
                "input: {input}"
            );
        }
    }

    #[test]
    fn rejects_insecure_opaque_and_invalid_origins() {
        let rejected = [
            "",
            "   ",
            "null",
            "NULL",
            "http://example.com",
            "http://example.com:8080",
            "http://localhost.evil.com",
            "http://test.example.com",
            "http://127.0.0.1.evil.com",
            "http://127.0.0.2",
            "http://0.0.0.0",
            "http://[::1]:8080",
            "http://test",
            "http://.test",
            "http://.localhost",
            "file:///etc/passwd",
            "file://localhost/Users/test/index.html",
            "data:text/html,<h1>hi</h1>",
            "about:blank",
            "javascript:alert(1)",
            "blob:https://example.com/1234",
            "ws://localhost:8080",
            "ftp://example.com",
            "https://",
            "https://.",
            "https://user:pass@example.com",
            "https://exa mple.com",
            "not a url",
        ];

        for input in rejected {
            assert!(!is_eligible_origin(input), "expected rejected: {input}");
            assert_eq!(
                normalize_eligible_origin(input),
                Err(DeadboltError::IneligibleOrigin {
                    origin: input.to_owned()
                }),
                "input: {input}"
            );
        }
    }
}
