//! The check of a second-factor code (`TwoFactorCodeValidator`).
//!
//! A TOTP code is checked against the decrypted secret in the window of the domain rules and then
//! spent by advancing the accepted time step with one conditional write; a recovery code is
//! compared with the stored hashes and then spent by one conditional write of its `used_at`. Of any
//! number of parallel attempts with the same code exactly one wins.

use std::sync::Arc;

use shared_domain::Clock;
use user_domain::credential::{RecoveryCodeHasher, SecretCipher};
use user_domain::two_factor::recovery_code::is_valid_format;
use user_domain::two_factor::totp::is_totp_code;
use user_domain::two_factor::{TotpVerifier, TwoFactorStore};
use user_domain::user::User;

use super::error::TwoFactorError;

/// What the check reads and writes.
#[derive(Debug, Clone)]
pub struct CheckerPorts {
    /// Checks a code against a secret.
    pub totp: Arc<dyn TotpVerifier>,
    /// Decrypts the secret of the account.
    pub cipher: Arc<dyn SecretCipher>,
    /// The recovery codes and the replay guard.
    pub store: Arc<dyn TwoFactorStore>,
    /// Compares a recovery code with its hash.
    pub hasher: Arc<dyn RecoveryCodeHasher>,
    /// The time.
    pub clock: Arc<dyn Clock>,
}

/// Which kind of code was spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consumed {
    /// A TOTP code: its time step is spent.
    Totp,
    /// A recovery code: it is used up.
    RecoveryCode,
}

/// Checks the codes of an account.
#[derive(Debug, Clone)]
pub struct CodeChecker {
    ports: CheckerPorts,
}

impl CodeChecker {
    /// The check over `ports`.
    #[must_use]
    pub const fn new(ports: CheckerPorts) -> Self {
        Self { ports }
    }

    /// Whether `code` is a TOTP code of the secret of `user` in the window, without spending its
    /// time step: confirming a setup must leave the step to the first sign-in
    /// (`verifyTotpForSetupOrFail`).
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::CodeInvalid`] when the code is not six digits, the account has no secret
    /// that decrypts, or the code is not one of the window.
    pub fn verify_for_setup(&self, user: &User, code: &str) -> Result<(), TwoFactorError> {
        if is_totp_code(code) && self.accepted_timestep(user, code).is_some() {
            Ok(())
        } else {
            Err(TwoFactorError::CodeInvalid)
        }
    }

    /// Checks `code`, a TOTP code or a recovery code, and spends it (`verifyAndConsumeOrFail`).
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::CodeInvalid`] for a code of neither shape, a wrong code, a replayed time
    /// step and a recovery code that is unknown or used; [`TwoFactorError::Failed`] when a store
    /// or the hasher fails.
    pub async fn verify_and_consume(
        &self,
        user: &User,
        code: &str,
    ) -> Result<Consumed, TwoFactorError> {
        if is_totp_code(code) {
            self.consume_totp(user, code).await
        } else if is_valid_format(code) {
            self.consume_recovery_code(user, code).await
        } else {
            Err(TwoFactorError::CodeInvalid)
        }
    }

    async fn consume_totp(&self, user: &User, code: &str) -> Result<Consumed, TwoFactorError> {
        let timestep = self
            .accepted_timestep(user, code)
            .ok_or(TwoFactorError::CodeInvalid)?;
        let advanced = self
            .ports
            .store
            .advance_totp_timestep(&user.id().to_string(), timestep)
            .await?;
        if advanced {
            Ok(Consumed::Totp)
        } else {
            Err(TwoFactorError::CodeInvalid)
        }
    }

    async fn consume_recovery_code(
        &self,
        user: &User,
        code: &str,
    ) -> Result<Consumed, TwoFactorError> {
        let stored = self
            .ports
            .store
            .find_recovery_codes(&user.id().to_string())
            .await?;
        for candidate in stored.iter().filter(|candidate| !candidate.is_used()) {
            if self
                .ports
                .hasher
                .matches(code, &candidate.code_hash)
                .await?
                && self
                    .ports
                    .store
                    .mark_recovery_code_used(&candidate.id, self.ports.clock.now())
                    .await?
            {
                return Ok(Consumed::RecoveryCode);
            }
        }
        Err(TwoFactorError::CodeInvalid)
    }

    /// The time step of `code` when it is in the window of the secret of `user`. A stored secret
    /// that does not decrypt is never used: it counts as no secret.
    fn accepted_timestep(&self, user: &User, code: &str) -> Option<i64> {
        let stored = user.two_factor_secret()?;
        let secret = self.ports.cipher.decrypt(stored).ok()?;
        self.ports
            .totp
            .resolve_accepted_timestep(&secret, code, self.ports.clock.now())
    }
}

#[cfg(test)]
mod tests;
