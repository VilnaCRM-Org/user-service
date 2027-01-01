//! Replaces the recovery codes (`RegenerateRecoveryCodesCommandHandler`): every old code stops
//! working and eight new ones are shown once. It needs a recent sign-in (sudo mode).

use shared_domain::AuditLog;
use std::sync::Arc;
use std::time::Duration;

use shared_domain::Clock;
use user_domain::access_token::Principal;
use user_domain::session::{SessionStore, SessionStoreError};
use user_domain::two_factor::TwoFactorEnrollment;
use user_domain::user::UserRepository;

use crate::audit;
use crate::session_guard::active_session;

use super::two_factor::{RecoveryCodeIssuer, TwoFactorError, resolve};

/// How long after the sign-in a sensitive change is allowed (`SUDO_MODE_TTL_SECONDS`).
pub const SUDO_MODE_TTL: Duration = Duration::from_secs(300);

/// What the regeneration reads and writes.
#[derive(Debug, Clone)]
pub struct RegeneratePorts {
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// The session of the caller.
    pub sessions: Arc<dyn SessionStore>,
    /// Stores the codes on the account as it is now.
    pub enrollment: Arc<dyn TwoFactorEnrollment>,
    /// Issues the recovery codes.
    pub issuer: RecoveryCodeIssuer,
    /// The time.
    pub clock: Arc<dyn Clock>,
}

/// Regenerates the recovery codes of the caller.
#[derive(Debug, Clone)]
pub struct RegenerateRecoveryCodesHandler {
    ports: RegeneratePorts,
}

impl RegenerateRecoveryCodesHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: RegeneratePorts) -> Self {
        Self { ports }
    }

    /// Replaces the recovery codes of `caller`, who calls from `client_address`, by eight new ones
    /// and returns them.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::AuthenticationRequired`] when the account is gone,
    /// [`TwoFactorError::NotEnabled`] when two-factor authentication is off,
    /// [`TwoFactorError::ReauthenticationRequired`] when the session is older than
    /// [`SUDO_MODE_TTL`] or unknown and [`TwoFactorError::Failed`] when a dependency fails.
    pub async fn regenerate(
        &self,
        caller: &Principal,
        client_address: &str,
    ) -> Result<Vec<String>, TwoFactorError> {
        self.replace(caller).await.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                Some(caller.subject()),
                caller.session_id(),
                client_address,
                error.refusal(),
            );
        })
    }

    async fn replace(&self, caller: &Principal) -> Result<Vec<String>, TwoFactorError> {
        let user = resolve(self.ports.users.as_ref(), caller).await?;
        if !user.is_two_factor_enabled() {
            return Err(TwoFactorError::NotEnabled);
        }
        self.assert_recent_sign_in(caller).await?;
        let user_id = user.id().to_string();
        let issued = self.ports.issuer.issue(&user_id).await?;
        self.ports
            .enrollment
            .replace_codes(&user, &issued.hashed)
            .await?;
        Ok(issued.plain)
    }

    /// The session of the access token must exist and be no older than the sudo-mode window; a
    /// revoked session does not count, unlike in PHP (see [`crate::session_guard`]).
    async fn assert_recent_sign_in(&self, caller: &Principal) -> Result<(), TwoFactorError> {
        if has_recent_session(
            self.ports.sessions.as_ref(),
            self.ports.clock.as_ref(),
            caller,
        )
        .await?
        {
            Ok(())
        } else {
            Err(TwoFactorError::ReauthenticationRequired)
        }
    }
}

/// Whether the session of `caller` exists and is no older than [`SUDO_MODE_TTL`]: the one rule of
/// the sudo mode, shared by the regeneration and the step-up checks.
///
/// # Errors
///
/// [`SessionStoreError`] when the session store fails.
pub(crate) async fn has_recent_session(
    sessions: &dyn SessionStore,
    clock: &dyn Clock,
    caller: &Principal,
) -> Result<bool, SessionStoreError> {
    let session = active_session(sessions, clock, caller).await?;
    let now = clock.now();
    Ok(session.is_some_and(|session| {
        session
            .created_at
            .checked_add(SUDO_MODE_TTL)
            .is_none_or(|expires| expires >= now)
    }))
}

#[cfg(test)]
mod tests;
