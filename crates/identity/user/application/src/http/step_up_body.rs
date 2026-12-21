//! The optional JSON body of a call that asks for a step-up: the second-factor code of an account
//! with two-factor authentication on.
//!
//! A `DELETE` has no body in most clients, so the body is optional and read leniently: anything
//! that is not a JSON object with a string `twoFactorCode` is read as no code, and the step-up
//! check then asks for it when the account needs one.

use serde::Deserialize;
use utoipa::ToSchema;

/// The body of a call that needs a second factor.
#[derive(Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = StepUpBody)]
pub struct StepUpBody {
    /// The current code of the authenticator app, or a recovery code; required when the account
    /// has two-factor authentication on.
    #[schema(example = "123456")]
    pub two_factor_code: Option<String>,
}

impl std::fmt::Debug for StepUpBody {
    /// Leaves the code out of the log lines.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("StepUpBody").finish_non_exhaustive()
    }
}

/// The `twoFactorCode` of `body`, when the body is a JSON object that has a string one.
#[must_use]
pub fn two_factor_code(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<StepUpBody>(body)
        .ok()?
        .two_factor_code
}

#[cfg(test)]
mod tests;
