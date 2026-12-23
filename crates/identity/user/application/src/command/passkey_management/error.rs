//! Why a passkey could not be listed or removed.

use user_domain::passkey::{PasskeyEventsFailed, PasskeyStoreError};
use user_domain::social::SocialIdentityError;
use user_domain::user::UserRepositoryError;

use crate::step_up::StepUpError;

/// A passkey could not be listed or removed.
#[derive(Debug, thiserror::Error)]
pub enum PasskeyManagementError {
    /// The caller does not hold `ROLE_USER`.
    #[error("access denied")]
    Forbidden,
    /// The token names no account.
    #[error("Authentication required.")]
    Unauthenticated,
    /// The caller has no passkey with that identifier. A passkey of another user answers the same,
    /// so that the answer says nothing about the passkeys of others.
    #[error("passkey not found")]
    NotFound,
    /// The passkey is the last way to sign in to an account without a known password.
    #[error("the last way to sign in cannot be removed")]
    LastSignInMethod,
    /// The step-up check refused the removal.
    #[error(transparent)]
    StepUp(#[from] StepUpError),
    /// A store failed or the event could not be written.
    #[error("the passkey could not be listed or removed")]
    Failed(#[source] PasskeyManagementFailure),
}

/// What failed behind a [`PasskeyManagementError::Failed`].
#[derive(Debug, thiserror::Error)]
pub enum PasskeyManagementFailure {
    /// The user store failed.
    #[error("the user store failed")]
    Users(#[source] UserRepositoryError),
    /// The credential store failed.
    #[error("the passkey store failed")]
    Store(#[source] PasskeyStoreError),
    /// The store of the linked providers failed.
    #[error("the store of the linked providers failed")]
    Identities(#[source] SocialIdentityError),
    /// The event of the removal could not be built or stored.
    #[error("the removal event could not be stored")]
    Events(#[source] PasskeyEventsFailed),
}

impl From<UserRepositoryError> for PasskeyManagementError {
    fn from(error: UserRepositoryError) -> Self {
        Self::Failed(PasskeyManagementFailure::Users(error))
    }
}

impl From<PasskeyStoreError> for PasskeyManagementError {
    fn from(error: PasskeyStoreError) -> Self {
        Self::Failed(PasskeyManagementFailure::Store(error))
    }
}

impl From<SocialIdentityError> for PasskeyManagementError {
    fn from(error: SocialIdentityError) -> Self {
        Self::Failed(PasskeyManagementFailure::Identities(error))
    }
}

impl From<PasskeyEventsFailed> for PasskeyManagementError {
    fn from(error: PasskeyEventsFailed) -> Self {
        Self::Failed(PasskeyManagementFailure::Events(error))
    }
}

impl PasskeyManagementError {
    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::Forbidden => Some("forbidden"),
            Self::Unauthenticated => Some("unauthenticated"),
            Self::StepUp(error) => error.refusal(),
            Self::NotFound | Self::LastSignInMethod | Self::Failed(..) => None,
        }
    }
}
