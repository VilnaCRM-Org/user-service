//! Starts the two-factor setup (`SetupTwoFactorCommandHandler`): a new secret, stored encrypted
//! and not yet in force.

use std::sync::Arc;

use user_domain::access_token::Principal;
use user_domain::credential::SecretCipher;
use user_domain::two_factor::{TotpGenerator, TotpSetup};
use user_domain::user::{UserColumn, UserRepository};

use super::two_factor::{TwoFactorError, resolve};

/// What the setup reads and writes.
#[derive(Debug, Clone)]
pub struct SetupPorts {
    /// The users.
    pub users: Arc<dyn UserRepository>,
    /// Creates the secret and the provisioning URI.
    pub totp: Arc<dyn TotpGenerator>,
    /// Encrypts the secret for storage.
    pub cipher: Arc<dyn SecretCipher>,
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

    /// Creates a secret for the caller, stores it encrypted and returns it with its `otpauth://`
    /// URI. Two-factor authentication stays off until [`confirm`](super::confirm_two_factor) runs;
    /// a second setup replaces the secret.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::AuthenticationRequired`] when the account is gone,
    /// [`TwoFactorError::AlreadyEnabled`] when two-factor authentication is on and
    /// [`TwoFactorError::Failed`] when the store or the cipher fails.
    pub async fn setup(&self, caller: &Principal) -> Result<TotpSetup, TwoFactorError> {
        let mut user = resolve(self.ports.users.as_ref(), caller).await?;
        if user.is_two_factor_enabled() {
            return Err(TwoFactorError::AlreadyEnabled);
        }
        let setup = self.ports.totp.create(user.email());
        user.set_two_factor_secret(Some(self.ports.cipher.encrypt(&setup.secret)?));
        self.ports
            .users
            .update_column(&user, UserColumn::TwoFactorSecret)
            .await?;
        Ok(setup)
    }
}

#[cfg(test)]
mod tests;
