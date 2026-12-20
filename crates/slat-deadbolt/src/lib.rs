#![forbid(unsafe_code)]
//! Direct Deadbolt daemon integration worker (`daemon.sock` IPC, origin
//! eligibility guard, zeroized credential handling, and mockable backend).

pub mod backend;
pub mod live;
pub mod mock;
pub mod origin;
pub mod types;

pub use backend::{BoxFuture, DeadboltBackend};
pub use live::LiveDeadboltBackend;
pub use mock::{MockDeadboltBackend, MockLogin, MockPasskey, MockUnlockBehavior, MockUnlockCall};
pub use origin::{is_eligible_origin, normalize_eligible_origin, validate_eligible_url};
pub use types::{
    DeadboltError, FillValues, GenerateRules, GeneratedPassword, LoginSummary,
    PasskeyAssertionResult, PasskeyCreateParams, PasskeyCreatedResult, PasskeyGetParams,
    PasskeyListResult, PasskeySummary, PasskeyVerify, SavedLogin, SubmitCheckResult, UnlockOutcome,
    VaultStatus,
};
