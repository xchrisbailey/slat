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

struct FastHttpOrigin<'a> {
    is_https: bool,
    scheme_is_lower: bool,
    host: &'a str,
    host_has_upper: bool,
    port: Option<u16>,
    auth_end: usize,
}

/// Zero-allocation fast-path parser for canonical ASCII `http://` / `https://` DNS origins.
/// Returns `None` for any edge case (non-HTTP(S), IPv4/IPv6, userinfo, percent-escapes,
/// non-ASCII, default/leading-zero ports, or unusual syntax) so the caller falls back to `url::Url`.
fn parse_fast_http_origin(raw: &str) -> Option<FastHttpOrigin<'_>> {
    let bytes = raw.as_bytes();
    let (is_https, scheme_len, scheme_is_lower) =
        if bytes.len() >= 8 && bytes[..8].eq_ignore_ascii_case(b"https://") {
            (true, 8, &bytes[..8] == b"https://")
        } else if bytes.len() >= 7 && bytes[..7].eq_ignore_ascii_case(b"http://") {
            (false, 7, &bytes[..7] == b"http://")
        } else {
            return None;
        };

    let mut auth_end = bytes.len();
    let mut colon_pos: Option<usize> = None;
    let mut host_has_upper = false;
    let mut last_dot: Option<usize> = None;

    for (i, &b) in bytes.iter().enumerate().skip(scheme_len) {
        match b {
            b'/' | b'?' | b'#' => {
                auth_end = i;
                break;
            }
            b':' => {
                if colon_pos.is_some() {
                    return None;
                }
                colon_pos = Some(i);
            }
            b'a'..=b'z' | b'0'..=b'9' | b'-' => {}
            b'A'..=b'Z' => {
                if colon_pos.is_none() {
                    host_has_upper = true;
                } else {
                    return None;
                }
            }
            b'.' => {
                if colon_pos.is_some() {
                    return None;
                }
                last_dot = Some(i);
            }
            _ => return None,
        }
    }

    let host_end = colon_pos.unwrap_or(auth_end);
    if host_end <= scheme_len {
        return None;
    }
    let host = &raw[scheme_len..host_end];
    // Defer IPv4 (or numeric last-label) & trailing-dot edge cases to WHATWG `url::Url`.
    let last_label_start = match last_dot {
        Some(dot) if dot + 1 < host_end => dot + 1,
        Some(_) => return None,
        None => scheme_len,
    };
    if !bytes[last_label_start].is_ascii_alphabetic() {
        return None;
    }

    let port = if let Some(cpos) = colon_pos {
        let port_bytes = &bytes[cpos + 1..auth_end];
        if port_bytes.is_empty() || port_bytes[0] == b'0' || port_bytes.len() > 5 {
            return None;
        }
        let mut p: u32 = 0;
        for &b in port_bytes {
            if !b.is_ascii_digit() {
                return None;
            }
            p = p * 10 + u32::from(b - b'0');
        }
        if p > u32::from(u16::MAX) {
            return None;
        }
        let p = p as u16;
        if (is_https && p == 443) || (!is_https && p == 80) {
            return None;
        }
        Some(p)
    } else {
        None
    };

    Some(FastHttpOrigin {
        is_https,
        scheme_is_lower,
        host,
        host_has_upper,
        port,
        auth_end,
    })
}

fn hardened_referrer_url_fallback(request_url: &str, trimmed: &str) -> Option<String> {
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

/// Applies strict-origin cross-origin referrer hardening and HTTPS->HTTP downgrade clearing.
///
/// Returns `Some(updated_referrer)` only when the outgoing `referrer_url` must be replaced (with
/// `""` meaning clear completely). Returns `None` for same-origin requests or empty referrers.
pub fn hardened_referrer(request_url: &str, referrer_url: &str) -> Option<String> {
    let trimmed = referrer_url.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let (Some(req), Some(ref_o)) = (
        parse_fast_http_origin(request_url),
        parse_fast_http_origin(trimmed),
    ) {
        if ref_o.is_https && !req.is_https {
            return Some(String::new());
        }
        if ref_o.is_https == req.is_https
            && ref_o.port == req.port
            && ref_o.host.eq_ignore_ascii_case(req.host)
        {
            return None;
        }
        if ref_o.scheme_is_lower && !ref_o.host_has_upper && &trimmed[ref_o.auth_end..] == "/" {
            return None;
        }
        let scheme = if ref_o.is_https {
            "https://"
        } else {
            "http://"
        };
        let mut out = String::with_capacity(scheme.len() + ref_o.host.len() + 7);
        out.push_str(scheme);
        if ref_o.host_has_upper {
            for b in ref_o.host.bytes() {
                out.push(b.to_ascii_lowercase() as char);
            }
        } else {
            out.push_str(ref_o.host);
        }
        if let Some(port) = ref_o.port {
            use std::fmt::Write as _;
            let _ = write!(out, ":{port}");
        }
        out.push('/');
        return if out == trimmed { None } else { Some(out) };
    }

    hardened_referrer_url_fallback(request_url, trimmed)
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
    fn pbt_hardened_referrer_fast_path_matches_url_reference() {
        let scheme = pbt_gen::one_of([
            pbt_gen::constant("https"),
            pbt_gen::constant("http"),
            pbt_gen::constant("HTTPS"),
            pbt_gen::constant("HTTP"),
            pbt_gen::constant("about"),
        ]);
        let host = pbt_gen::one_of([
            pbt_gen::constant("example.com"),
            pbt_gen::constant("Example.COM"),
            pbt_gen::constant("cdn.assets.net"),
            pbt_gen::constant("127.0.0.1"),
            pbt_gen::constant("[::1]"),
            pbt_gen::constant("localhost"),
        ]);
        let port = pbt_gen::one_of([
            pbt_gen::constant(""),
            pbt_gen::constant(":80"),
            pbt_gen::constant(":443"),
            pbt_gen::constant(":8080"),
            pbt_gen::constant(":08080"),
        ]);
        let path = pbt_gen::one_of([
            pbt_gen::constant(""),
            pbt_gen::constant("/"),
            pbt_gen::constant("/a/b?q=1#top"),
            pbt_gen::constant("/static/app.js"),
        ]);
        let url_gen = pbt_gen::tuple((scheme, host, port, path)).map(|(s, h, p, path)| {
            if s == "about" {
                "about:blank".to_string()
            } else {
                format!("{s}://{h}{p}{path}")
            }
        });

        property(
            pbt_gen::tuple((url_gen.clone(), url_gen)),
            |_cx, (req, refr)| {
                let actual = hardened_referrer(&req, &refr);
                let expected = hardened_referrer_url_fallback(&req, refr.trim());
                prop_assert_eq!(actual, expected);
            },
        )
        .check();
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
