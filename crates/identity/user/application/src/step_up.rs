//! The step-up checks of the sensitive account changes (`StepUpAuthenticationValidator`): a
//! sign-in no older than the sudo-mode window, and a second factor when the account has one.
//!
//! The changes that need it are listed in the step-up table: the change of the e-mail address
//! (story 8.1) and the first password of a provider account (story 8.3). The regeneration of the
//! recovery codes checks the recent sign-in on its own.

use std::sync::Arc;

use shared_domain::Clock;
use user_domain::access_token::Principal;
use user_domain::session::{SessionStore, SessionStoreError};
use user_domain::user::User;

use crate::command::regenerate_recovery_codes::has_recent_session;
use crate::command::two_factor::{CodeChecker, TwoFactorError};
use crate::session_guard::SessionGuard;

/// Why a step-up check refused a change. The messages are the PHP ones.
#[derive(Debug, thiserror::Error)]
pub enum StepUpError {
    /// The session is older than [`SUDO_MODE_TTL`](crate::command::regenerate_recovery_codes::SUDO_MODE_TTL), unknown, or the token has none.
    #[error("Re-authentication required.")]
    ReauthenticationRequired,
    /// The account has two-factor authentication on and the request carries no code.
    #[error("Two-factor code required.")]
    CodeRequired,
    /// The code is wrong, replayed or used up.
    #[error("Invalid two-factor code.")]
    CodeInvalid,
    /// Too many wrong codes of the account: its second factor is locked.
    #[error("Too many two-factor attempts. Try again later.")]
    TooManyAttempts {
        /// How long the client should wait.
        retry_after: std::time::Duration,
    },
    /// The queue of the hasher is full: the code was not looked at, and the client may retry.
    #[error("The service is temporarily unavailable. Please try again later.")]
    Unavailable {
        /// How long the client should wait.
        retry_after: std::time::Duration,
    },
    /// The session store or a two-factor store failed.
    #[error("the step-up check failed")]
    Failed(#[source] TwoFactorError),
}

impl From<SessionStoreError> for StepUpError {
    fn from(error: SessionStoreError) -> Self {
        Self::Failed(TwoFactorError::from(error))
    }
}

impl From<TwoFactorError> for StepUpError {
    fn from(error: TwoFactorError) -> Self {
        match error {
            TwoFactorError::CodeInvalid => Self::CodeInvalid,
            TwoFactorError::TooManyAttempts { retry_after } => {
                Self::TooManyAttempts { retry_after }
            }
            TwoFactorError::Unavailable { retry_after } => Self::Unavailable { retry_after },
            other @ (TwoFactorError::AuthenticationRequired
            | TwoFactorError::AccessDenied
            | TwoFactorError::AccountUnconfirmed
            | TwoFactorError::AlreadyEnabled
            | TwoFactorError::NotEnabled
            | TwoFactorError::SetupNotInitiated
            | TwoFactorError::ReauthenticationRequired
            | TwoFactorError::Failed(_)) => Self::Failed(other),
        }
    }
}

/// What the checks read.
#[derive(Debug, Clone)]
pub struct StepUpPorts {
    /// The session of the caller.
    pub sessions: Arc<dyn SessionStore>,
    /// Checks and spends the second-factor code.
    pub checker: CodeChecker,
    /// The time.
    pub clock: Arc<dyn Clock>,
}

/// The step-up checks.
#[derive(Debug, Clone)]
pub struct StepUp {
    ports: StepUpPorts,
}

impl StepUp {
    /// The checks over `ports`.
    #[must_use]
    pub const fn new(ports: StepUpPorts) -> Self {
        Self { ports }
    }

    /// The guard of the session of a caller, for a change that needs no recent sign-in.
    #[must_use]
    pub fn session(&self) -> SessionGuard {
        SessionGuard::new(
            Arc::clone(&self.ports.sessions),
            Arc::clone(&self.ports.clock),
        )
    }

    /// The session of the access token must be active.
    ///
    /// # Errors
    ///
    /// [`StepUpError::ReauthenticationRequired`] for an ended or missing session and
    /// [`StepUpError::Failed`] when the session store fails.
    pub async fn assert_signed_in(&self, caller: &Principal) -> Result<(), StepUpError> {
        if self.session().holds(caller).await? {
            Ok(())
        } else {
            Err(StepUpError::ReauthenticationRequired)
        }
    }

    /// The session of the access token must be active and no older than the sudo-mode window.
    ///
    /// # Errors
    ///
    /// [`StepUpError::ReauthenticationRequired`] for an old, unknown or missing session and
    /// [`StepUpError::Failed`] when the session store fails.
    pub async fn assert_recent_sign_in(&self, caller: &Principal) -> Result<(), StepUpError> {
        if has_recent_session(
            self.ports.sessions.as_ref(),
            self.ports.clock.as_ref(),
            caller,
        )
        .await?
        {
            Ok(())
        } else {
            Err(StepUpError::ReauthenticationRequired)
        }
    }

    /// Whether an account with two-factor authentication on sent a code at all; nothing is spent.
    ///
    /// # Errors
    ///
    /// [`StepUpError::CodeRequired`] for a missing or empty code.
    pub fn assert_code_sent(user: &User, code: Option<&str>) -> Result<(), StepUpError> {
        if user.is_two_factor_enabled() && code.is_none_or(str::is_empty) {
            return Err(StepUpError::CodeRequired);
        }
        Ok(())
    }

    /// An account with two-factor authentication on must send a code, which is checked and spent.
    ///
    /// # Errors
    ///
    /// [`StepUpError::CodeRequired`] for a missing or empty code, [`StepUpError::CodeInvalid`] for
    /// a code that does not pass and [`StepUpError::Failed`] when a store fails.
    pub async fn assert_second_factor(
        &self,
        user: &User,
        code: Option<&str>,
    ) -> Result<(), StepUpError> {
        if !user.is_two_factor_enabled() {
            return Ok(());
        }
        let Some(code) = code.filter(|code| !code.is_empty()) else {
            return Err(StepUpError::CodeRequired);
        };
        self.ports.checker.verify_and_consume(user, code).await?;
        Ok(())
    }

    /// Both checks, the sign-in first.
    ///
    /// # Errors
    ///
    /// See [`StepUp::assert_recent_sign_in`] and [`StepUp::assert_second_factor`].
    pub async fn assert_step_up(
        &self,
        caller: &Principal,
        user: &User,
        code: Option<&str>,
    ) -> Result<(), StepUpError> {
        self.assert_recent_sign_in(caller).await?;
        self.assert_second_factor(user, code).await
    }
}

#[cfg(test)]
pub(crate) mod doubles;
impl StepUpError {
    /// The reason of the audit line, when the caller may not make the change.
    pub(crate) const fn refusal(&self) -> Option<&'static str> {
        match self {
            Self::ReauthenticationRequired => Some("reauthentication_required"),
            Self::CodeRequired => Some("second_factor_required"),
            Self::CodeInvalid => Some("second_factor_invalid"),
            Self::TooManyAttempts { .. } => Some("second_factor_locked"),
            Self::Unavailable { .. } | Self::Failed(..) => None,
        }
    }
}

#[cfg(test)]
mod tests;
