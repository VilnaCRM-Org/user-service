//! Starts the two-factor setup (`SetupTwoFactorCommandHandler`): a new secret, stored encrypted
//! and not yet in force.
//!
//! It needs a recent sign-in (sudo mode), as the other changes of the security of the account do;
//! the confirmation needs no check of its own, because it only completes a secret that a setup of
//! a recent sign-in stored.

use shared_domain::AuditLog;
use std::sync::Arc;

use shared_domain::Clock;
use user_domain::access_token::Principal;
use user_domain::credential::SecretCipher;
use user_domain::session::SessionStore;
use user_domain::two_factor::{TotpGenerator, TotpSetup, TwoFactorEnrollment};
use user_domain::user::UserRepository;

use crate::audit;

use super::regenerate_recovery_codes::has_recent_session;
use super::two_factor::{TwoFactorError, resolve};

/// What the setup reads and writes.
#[derive(Debug, Clone)]
pub struct SetupPorts {
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// Creates the secret and the provisioning URI.
    pub totp: Arc<dyn TotpGenerator>,
    /// Encrypts the secret for storage.
    pub cipher: Arc<dyn SecretCipher>,
    /// Stores the secret on the account as it is now.
    pub enrollment: Arc<dyn TwoFactorEnrollment>,
    /// The session of the caller.
    pub sessions: Arc<dyn SessionStore>,
    /// The time.
    pub clock: Arc<dyn Clock>,
}

/// Starts the setup of two-factor authentication for the caller.
#[derive(Debug, Clone)]
pub struct SetupTwoFactorHandler {
    ports: SetupPorts,
}

impl SetupTwoFactorHandler {
    /// The handler over `ports`.
    #[must_use]
    pub const fn new(ports: SetupPorts) -> Self {
        Self { ports }
    }

    /// Creates a secret for `caller`, who calls from `client_address`, stores it encrypted and
    /// returns it with its `otpauth://` URI. Two-factor authentication stays off until
    /// [`confirm`](super::confirm_two_factor) runs; a second setup replaces the secret.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::AuthenticationRequired`] when the account is gone,
    /// [`TwoFactorError::AccountUnconfirmed`] when the address of the account is not confirmed,
    /// [`TwoFactorError::AlreadyEnabled`] when two-factor authentication is on,
    /// [`TwoFactorError::ReauthenticationRequired`] when the session is older than
    /// [`SUDO_MODE_TTL`](super::regenerate_recovery_codes::SUDO_MODE_TTL) or unknown and
    /// [`TwoFactorError::Failed`] when a dependency fails. Nothing is stored for any of them.
    pub async fn setup(
        &self,
        caller: &Principal,
        client_address: &str,
    ) -> Result<TotpSetup, TwoFactorError> {
        self.store_secret(caller).await.inspect_err(|error| {
            audit::refused_change(
                self.ports.audit.as_ref(),
                Some(caller.subject()),
                caller.session_id(),
                client_address,
                error.refusal(),
            );
        })
    }

    async fn store_secret(&self, caller: &Principal) -> Result<TotpSetup, TwoFactorError> {
        let mut user = resolve(self.ports.users.as_ref(), caller).await?;
        if !user.is_confirmed() {
            return Err(TwoFactorError::AccountUnconfirmed);
        }
        if user.is_two_factor_enabled() {
            return Err(TwoFactorError::AlreadyEnabled);
        }
        if !has_recent_session(
            self.ports.sessions.as_ref(),
            self.ports.clock.as_ref(),
            caller,
        )
        .await?
        {
            return Err(TwoFactorError::ReauthenticationRequired);
        }
        let setup = self.ports.totp.create(user.email());
        user.set_two_factor_secret(Some(self.ports.cipher.encrypt(&setup.secret)?));
        self.ports.enrollment.set_up(&user).await?;
        Ok(setup)
    }
}

#[cfg(test)]
mod tests;
