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
