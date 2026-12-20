#![forbid(unsafe_code)]
//! Network-layer ad/tracker blocking, HTTPS-First policy, and Chromium privacy catalog.

pub mod blocker;
pub mod chromium_policy;
pub mod https_first;
pub mod tracking;

pub use blocker::{
    AdBlocker, BlockDecision, CosmeticResources, PrivacyError, ResourceType, compile_snapshot,
    default_filter_dir,
};
pub use chromium_policy::{
    DISABLED_CHROMIUM_FEATURES, LOCK_CHROME_SERVICE_PREFS, PrefValue, SEC_GPC_HEADER,
    THIRD_PARTY_COOKIE_PREFS, disable_features_switch_value,
};
pub use https_first::HttpsFirstPolicy;
pub use tracking::{hardened_referrer, strip_tracking_params};
