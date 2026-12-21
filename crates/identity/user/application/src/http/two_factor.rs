//! What the REST and the GraphQL adapter of the two-factor use cases share: the state with the
//! four handlers and the rules of a code.

pub mod rules;

#[cfg(test)]
pub(crate) mod harness;

use std::sync::Arc;

use crate::command::confirm_two_factor::ConfirmTwoFactorHandler;
use crate::command::disable_two_factor::DisableTwoFactorHandler;
use crate::command::regenerate_recovery_codes::RegenerateRecoveryCodesHandler;
use crate::command::setup_two_factor::SetupTwoFactorHandler;

/// The seconds of the `Retry-After` header of a 503.
#[derive(Debug, utoipa::ToSchema)]
#[schema(value_type = u64, format = "int64", minimum = 1)]
#[expect(dead_code, reason = "the type only documents the schema of the header")]
pub struct RetryAfterSeconds(u64);

/// The handlers of the two-factor routes and mutations.
#[derive(Debug, Clone)]
pub struct TwoFactorState {
    /// Starts the setup.
    pub setup: Arc<SetupTwoFactorHandler>,
    /// Confirms the setup.
    pub confirm: Arc<ConfirmTwoFactorHandler>,
    /// Turns two-factor authentication off.
    pub disable: Arc<DisableTwoFactorHandler>,
    /// Replaces the recovery codes.
    pub regenerate: Arc<RegenerateRecoveryCodesHandler>,
}
