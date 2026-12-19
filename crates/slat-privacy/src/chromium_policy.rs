//! Helium-inspired Chromium 158 privacy lockdown catalog.
//!
//! Disables background telemetry, ad-measurement, AI, and Google account/autofill services
//! at the `CefSettings` / `RequestContext` preference layer so `slat-engine` produces zero
//! unsolicited network traffic on startup while preserving `PrivateStateTokens` for
//! Cloudflare Turnstile compatibility.

/// Typed Chromium `RequestContext` preference value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefValue {
    Bool(bool),
    Int(i32),
    String(&'static str),
}

/// Exact 34 Chromium 158 features passed to `--disable-features=...`.
///
/// Intentionally omits `PrivateStateTokens` so Turnstile verification continues working.
pub const DISABLED_CHROMIUM_FEATURES: [&str; 34] = [
    "MediaRouter",
    "DialMediaRouteProvider",
    "CastMediaRouteProvider",
    "WebRtcHideLocalIpsWithMdns",
    "ConnectionAllowlists",
    "AutofillServerCommunication",
    "NetworkTimeServiceQuerying",
    "AimEnabled",
    "SafeBrowsingHashPrefixRealTimeLookups",
    "ExtensionTelemetry",
    "PasswordLeakDetection",
    "AutofillEnableAccountWalletStorage",
    "BrowsingTopics",
    "Fledge",
    "AdInterestGroupAPI",
    "ConversionMeasurement",
    "SharedStorageAPI",
    "WebPayments",
    "ServiceWorkerPaymentApps",
    "TranslationAPI",
    "LanguageDetectionAPI",
    "OptimizationHints",
    "OptimizationHintsFetching",
    "OnDeviceModelService",
    "OptimizationGuideModelExecution",
    "Translate",
    "FencedFrames",
    "FedCmDelegation",
    "FedCmMultipleIdentityProviders",
    "AIPromptAPI",
    "AISummarizationAPI",
    "AIWriterAPI",
    "AIRewriterAPI",
    "AIProofreadingAPI",
];

/// Exact 23 `RequestContext` service lockdown preferences applied on browser context init.
pub const LOCK_CHROME_SERVICE_PREFS: [(&str, PrefValue); 23] = [
    ("safebrowsing.enabled", PrefValue::Bool(false)),
    ("safebrowsing.enhanced", PrefValue::Bool(false)),
    (
        "safebrowsing.scout_reporting_enabled",
        PrefValue::Bool(false),
    ),
    (
        "safebrowsing.extended_reporting_opt_in_allowed",
        PrefValue::Bool(false),
    ),
    ("signin.allowed", PrefValue::Bool(false)),
    ("credentials_enable_service", PrefValue::Bool(false)),
    (
        "profile.password_manager_leak_detection",
        PrefValue::Bool(false),
    ),
    ("autofill.enabled", PrefValue::Bool(false)),
    ("autofill.profile_enabled", PrefValue::Bool(false)),
    ("autofill.credit_card_enabled", PrefValue::Bool(false)),
    ("payments.can_make_payment_enabled", PrefValue::Bool(false)),
    ("privacy_sandbox.apis_enabled", PrefValue::Bool(false)),
    ("privacy_sandbox.apis_enabled_v2", PrefValue::Bool(false)),
    ("privacy_sandbox.m1.topics_enabled", PrefValue::Bool(false)),
    ("privacy_sandbox.m1.fledge_enabled", PrefValue::Bool(false)),
    (
        "privacy_sandbox.m1.ad_measurement_enabled",
        PrefValue::Bool(false),
    ),
    (
        "privacy_sandbox.first_party_sets_enabled",
        PrefValue::Bool(false),
    ),
    ("translate.enabled", PrefValue::Bool(false)),
    ("search.suggest_enabled", PrefValue::Bool(false)),
    (
        "url_keyed_anonymized_data_collection.enabled",
        PrefValue::Bool(false),
    ),
    ("dns_prefetching.enabled", PrefValue::Bool(false)),
    ("net.network_prediction_options", PrefValue::Int(2)),
    (
        "webrtc.ip_handling_policy",
        PrefValue::String("disable_non_proxied_udp"),
    ),
];

/// Third-party cookie blocking preferences applied to the shared Chromium `RequestContext`.
pub const THIRD_PARTY_COOKIE_PREFS: [(&str, PrefValue); 2] = [
    ("profile.cookie_controls_mode", PrefValue::Int(1)),
    ("profile.block_third_party_cookies", PrefValue::Bool(true)),
];

/// Global Privacy Control header injected at the request layer.
pub const SEC_GPC_HEADER: (&str, &str) = ("Sec-GPC", "1");

/// Returns the comma-separated value for Chromium's `--disable-features` switch.
pub fn disable_features_switch_value() -> String {
    DISABLED_CHROMIUM_FEATURES.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn disabled_features_catalog_has_exact_34_unique_entries_and_preserves_turnstile() {
        assert_eq!(DISABLED_CHROMIUM_FEATURES.len(), 34);
        let unique: HashSet<&str> = DISABLED_CHROMIUM_FEATURES.iter().copied().collect();
        assert_eq!(unique.len(), 34);
        assert!(!unique.contains("PrivateStateTokens"));

        let joined = disable_features_switch_value();
        assert_eq!(joined.split(',').count(), 34);
        assert!(joined.contains("MediaRouter"));
        assert!(joined.contains("AIProofreadingAPI"));
    }

    #[test]
    fn lockdown_and_cookie_prefs_match_exact_counts_and_values() {
        assert_eq!(LOCK_CHROME_SERVICE_PREFS.len(), 23);
        let unique_keys: HashSet<&str> =
            LOCK_CHROME_SERVICE_PREFS.iter().map(|(k, _)| *k).collect();
        assert_eq!(unique_keys.len(), 23);

        assert!(
            LOCK_CHROME_SERVICE_PREFS
                .contains(&("net.network_prediction_options", PrefValue::Int(2)))
        );
        assert!(LOCK_CHROME_SERVICE_PREFS.contains(&(
            "webrtc.ip_handling_policy",
            PrefValue::String("disable_non_proxied_udp")
        )));
        assert!(LOCK_CHROME_SERVICE_PREFS.contains(&("signin.allowed", PrefValue::Bool(false))));

        assert_eq!(THIRD_PARTY_COOKIE_PREFS.len(), 2);
        assert_eq!(
            THIRD_PARTY_COOKIE_PREFS[0],
            ("profile.cookie_controls_mode", PrefValue::Int(1))
        );
        assert_eq!(
            THIRD_PARTY_COOKIE_PREFS[1],
            ("profile.block_third_party_cookies", PrefValue::Bool(true))
        );
        assert_eq!(SEC_GPC_HEADER, ("Sec-GPC", "1"));
    }
}
