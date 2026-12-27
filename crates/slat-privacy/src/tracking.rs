//! Request-layer tracking query parameter stripping and referrer hardening.

use url::Url;

fn is_tracking_param_bytes(name: &[u8]) -> bool {
    let n = name.len();
    if n >= 4
        && name[0].eq_ignore_ascii_case(&b'u')
        && name[1].eq_ignore_ascii_case(&b't')
        && name[2].eq_ignore_ascii_case(&b'm')
        && name[3] == b'_'
    {
        return true;
    }
    match n {
        2 => name.eq_ignore_ascii_case(b"si"),
        4 => name.eq_ignore_ascii_case(b"igsh"),
        5 => {
            name.eq_ignore_ascii_case(b"gclid")
                || name.eq_ignore_ascii_case(b"dclid")
                || name.eq_ignore_ascii_case(b"yclid")
                || name.eq_ignore_ascii_case(b"_hsmi")
                || name.eq_ignore_ascii_case(b"s_cid")
        }
        6 => {
            name.eq_ignore_ascii_case(b"fbclid")
                || name.eq_ignore_ascii_case(b"gbraid")
                || name.eq_ignore_ascii_case(b"wbraid")
                || name.eq_ignore_ascii_case(b"mc_cid")
                || name.eq_ignore_ascii_case(b"mc_eid")
                || name.eq_ignore_ascii_case(b"igshid")
                || name.eq_ignore_ascii_case(b"_hsenc")
                || name.eq_ignore_ascii_case(b"twclid")
        }
        7 => {
            name.eq_ignore_ascii_case(b"msclkid")
                || name.eq_ignore_ascii_case(b"mkt_tok")
                || name.eq_ignore_ascii_case(b"vero_id")
        }
        8 => name.eq_ignore_ascii_case(b"wickedid"),
        10 => name.eq_ignore_ascii_case(b"oly_enc_id") || name.eq_ignore_ascii_case(b"rb_clickid"),
        11 => name.eq_ignore_ascii_case(b"oly_anon_id"),
        _ => false,
    }
}

fn is_tracking_param(name: &str) -> bool {
    is_tracking_param_bytes(name.as_bytes())
}

fn strip_tracking_params_url_fallback(raw_url: &str) -> Option<String> {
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

/// Strips known tracking query parameters from `raw_url` while keeping functional query
/// parameters and any URL fragment intact. Returns `None` when nothing changed or `raw_url` is
/// not an HTTP(S) URL.
pub fn strip_tracking_params(raw_url: &str) -> Option<String> {
    let bytes = raw_url.as_bytes();
    let len = bytes.len();

    let scheme_len = if len >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://") {
        8
    } else if len >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://") {
        7
    } else {
        return None;
    };

    let mut q_pos = len;
    let mut hash_pos = len;
    for (idx, &b) in bytes.iter().enumerate().skip(scheme_len) {
        if b == b'?' && q_pos == len {
            q_pos = idx;
        } else if b == b'#' {
            hash_pos = idx;
            break;
        }
    }
    if q_pos == len || q_pos <= scheme_len {
        return None;
    }

    let q_start = q_pos + 1;
    let q_end = hash_pos;

    // Zero-allocation fast scan: bail out immediately if no tracking param is present.
    // Fall back to full `url::Url` parsing if any parameter key contains `%` or `+`.
    let mut any_stripped = false;
    let mut pos = q_start;
    while pos <= q_end {
        let mut seg_end = pos;
        let mut eq_pos = q_end;
        let mut key_needs_decode = false;
        while seg_end < q_end && bytes[seg_end] != b'&' {
            let b = bytes[seg_end];
            if b == b'=' && eq_pos == q_end {
                eq_pos = seg_end;
            } else if eq_pos == q_end && (b == b'%' || b == b'+') {
                key_needs_decode = true;
            }
            seg_end += 1;
        }
        if key_needs_decode {
            return strip_tracking_params_url_fallback(raw_url);
        }
        let key_end = eq_pos.min(seg_end);
        if seg_end > pos && is_tracking_param_bytes(&bytes[pos..key_end]) {
            any_stripped = true;
            // Continue scanning remaining keys only if we haven't checked for percent-encoding yet;
            // no need to re-scan once we know a fallback could only matter for encoded keys, so
            // check remaining keys for `%`/`+` during rebuild or break when clean.
            break;
        }
        if seg_end >= q_end {
            break;
        }
        pos = seg_end + 1;
    }
    if !any_stripped {
        return None;
    }

    // Second pass: rebuild directly into a `String` (all split points are ASCII bytes).
    let mut out = String::with_capacity(len);
    out.push_str(&raw_url[..q_pos]);
    let mut wrote_query = false;
    let mut pos = q_start;
    while pos <= q_end {
        let mut seg_end = pos;
        let mut eq_pos = q_end;
        let mut key_needs_decode = false;
        while seg_end < q_end && bytes[seg_end] != b'&' {
            let b = bytes[seg_end];
            if b == b'=' && eq_pos == q_end {
                eq_pos = seg_end;
            } else if eq_pos == q_end && (b == b'%' || b == b'+') {
                key_needs_decode = true;
            }
            seg_end += 1;
        }
        if key_needs_decode {
            return strip_tracking_params_url_fallback(raw_url);
        }
        let key_end = eq_pos.min(seg_end);
        if seg_end > pos && !is_tracking_param_bytes(&bytes[pos..key_end]) {
            out.push(if wrote_query { '&' } else { '?' });
            out.push_str(&raw_url[pos..seg_end]);
            wrote_query = true;
        }
        if seg_end >= q_end {
            break;
        }
        pos = seg_end + 1;
    }
    if hash_pos < len {
        out.push_str(&raw_url[hash_pos..]);
    }
    Some(out)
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

    #[test]
    fn fast_matcher_covers_every_exact_tracking_param_case_insensitively() {
        for param in TRACKING_EXACT_PARAMS {
            assert!(is_tracking_param(param), "missing lowercase {param}");
            assert!(
                is_tracking_param(&param.to_ascii_uppercase()),
                "missing uppercase {param}"
            );
        }
        assert!(is_tracking_param("utm_source"));
        assert!(is_tracking_param("UTM_MEDIUM"));
        assert!(!is_tracking_param("utm"));
        assert!(!is_tracking_param("keep"));
        assert!(!is_tracking_param("session_id"));
    }

    #[test]
    fn strips_tracking_params_edge_cases() {
        // Query-like syntax inside a fragment must never be touched.
        assert_eq!(
            strip_tracking_params("https://example.com/page#section?utm_source=1"),
            None
        );
        // Uppercase scheme & tracking param names.
        assert_eq!(
            strip_tracking_params("HTTPS://example.com/p?UTM_SOURCE=mail&keep=1&FBCLID=abc#top"),
            Some("HTTPS://example.com/p?keep=1#top".to_string())
        );
        // Percent-encoded tracking key falls back to url::Url decoding.
        assert_eq!(
            strip_tracking_params("https://example.com/p?%75tm_source=mail&keep=1#sec"),
            Some("https://example.com/p?keep=1#sec".to_string())
        );
        // Tracking param followed by percent-encoded tracking key.
        assert_eq!(
            strip_tracking_params("https://example.com/p?fbclid=1&%67clid=2&keep=1"),
            Some("https://example.com/p?keep=1".to_string())
        );
        // Valueless functional parameter is preserved cleanly.
        assert_eq!(
            strip_tracking_params("https://example.com/p?keep&fbclid=1"),
            Some("https://example.com/p?keep".to_string())
        );
        // Missing authority before query returns None.
        assert_eq!(strip_tracking_params("http://?utm_source=1"), None);
    }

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
