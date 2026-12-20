//! Request-layer tracking query parameter stripping and referrer hardening.

use url::Url;

const TRACKING_EXACT_PARAMS: [&str; 22] = [
    "fbclid",
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "mc_cid",
    "mc_eid",
    "igshid",
    "igsh",
    "si",
    "yclid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "vero_id",
    "oly_enc_id",
    "oly_anon_id",
    "rb_clickid",
    "s_cid",
    "twclid",
    "wickedid",
];

fn is_tracking_param(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("utm_") || TRACKING_EXACT_PARAMS.contains(&lower.as_str())
}

/// Strips known tracking query parameters from `raw_url` while keeping functional query
/// parameters and any URL fragment intact. Returns `None` when nothing changed or `raw_url` is
/// not an HTTP(S) URL.
pub fn strip_tracking_params(raw_url: &str) -> Option<String> {
    let mut parsed = Url::parse(raw_url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    parsed.query()?;

    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| !is_tracking_param(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    let original_count = parsed.query_pairs().count();
    if kept.len() == original_count {
        return None;
    }

    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = parsed.query_pairs_mut();
        ser.clear();
        for (k, v) in kept {
            ser.append_pair(&k, &v);
        }
    }
    Some(parsed.into())
}

/// Applies strict-origin cross-origin referrer hardening and HTTPS->HTTP downgrade clearing.
///
/// Returns `Some(updated_referrer)` only when the outgoing `referrer_url` must be replaced (with
/// `""` meaning clear completely). Returns `None` for same-origin requests or empty referrers.
pub fn hardened_referrer(request_url: &str, referrer_url: &str) -> Option<String> {
    let trimmed = referrer_url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Ok(req) = Url::parse(request_url) else {
        return Some(String::new());
    };
    let Ok(ref_url) = Url::parse(trimmed) else {
        return Some(String::new());
    };

    if ref_url.scheme() == "https" && req.scheme() == "http" {
        return Some(String::new());
    }

    if req.origin() == ref_url.origin() {
        return None;
    }

    if !matches!(ref_url.scheme(), "http" | "https") {
        return Some(String::new());
    }

    let Some(host) = ref_url.host_str() else {
        return Some(String::new());
    };
    let origin_ref = match ref_url.port() {
        Some(port) => format!("{}://{host}:{port}/", ref_url.scheme()),
        None => format!("{}://{host}/", ref_url.scheme()),
    };
    if origin_ref == trimmed {
        None
    } else {
        Some(origin_ref)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tear_pbt::r#gen as pbt_gen;
    use tear_pbt::prelude::*;

    #[test]
    fn strips_tracking_params_preserving_functional_params_and_fragment() {
        assert_eq!(
            strip_tracking_params(
                "https://example.com/path?utm_source=x&keep=1&fbclid=abc&gclid=xyz&utm_campaign=fall#sec"
            ),
            Some("https://example.com/path?keep=1#sec".to_string())
        );
        assert_eq!(
            strip_tracking_params("https://example.com/post?fbclid=only#top"),
            Some("https://example.com/post#top".to_string())
        );
        assert_eq!(
            strip_tracking_params("https://example.com/search?q=slat&page=2"),
            None
        );
        assert_eq!(
            strip_tracking_params("data:text/html,hi?utm_source=1"),
            None
        );
    }

    #[test]
    fn referrer_hardening_preserves_same_origin_and_strips_cross_origin_and_downgrade() {
        assert_eq!(
            hardened_referrer(
                "https://news.example.com/a/b",
                "https://news.example.com/home?q=1"
            ),
            None
        );
        assert_eq!(
            hardened_referrer(
                "http://insecure.example.com/",
                "https://auth.example.com/token"
            ),
            Some(String::new())
        );
        assert_eq!(
            hardened_referrer(
                "https://cdn.example.net/app.js",
                "https://news.example.com/private/article?secret=1"
            ),
            Some("https://news.example.com/".to_string())
        );
        assert_eq!(
            hardened_referrer(
                "https://cdn.example.net/app.js",
                "https://news.example.com/"
            ),
            None
        );
    }

    #[test]
    fn pbt_stripped_url_never_retains_utm_or_click_ids() {
        let host = pbt_gen::string_of(pbt_gen::char_range('a'..='z'), 3..=8)
            .map(|label| format!("{label}.example"));
        let param = pbt_gen::one_of([
            pbt_gen::constant("utm_source=news"),
            pbt_gen::constant("utm_medium=email"),
            pbt_gen::constant("fbclid=1234"),
            pbt_gen::constant("gclid=abcd"),
            pbt_gen::constant("igshid=999"),
            pbt_gen::constant("keep=yes"),
        ]);
        let queries = pbt_gen::vec(param, 1..=5);
        property(
            pbt_gen::tuple((host, queries)),
            |_cx, (host, query_parts)| {
                let url = format!("https://{host}/item?{}#frag", query_parts.join("&"));
                let resulting = strip_tracking_params(&url).unwrap_or(url);
                let parsed = Url::parse(&resulting).expect("valid URL after stripping");
                for (k, _) in parsed.query_pairs() {
                    prop_assert!(!is_tracking_param(&k));
                }
                prop_assert!(parsed.fragment() == Some("frag"));
            },
        )
        .check();
    }
}
