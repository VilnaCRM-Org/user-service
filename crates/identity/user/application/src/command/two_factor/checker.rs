//! The check of a second-factor code (`TwoFactorCodeValidator`).
//!
//! A TOTP code is checked against the decrypted secret in the window of the domain rules and then
//! spent by advancing the accepted time step with one conditional write; a recovery code is
//! compared with the stored hashes and then spent by one conditional write of its `used_at`. Of any
//! number of parallel attempts with the same code exactly one wins.

use std::sync::Arc;

use futures_util::StreamExt as _;
use futures_util::stream::FuturesUnordered;
use shared_domain::Clock;
use user_domain::credential::{RecoveryCodeHasher, SecretCipher};
use user_domain::two_factor::recovery_code::is_valid_format;
use user_domain::two_factor::totp::is_totp_code;
use user_domain::two_factor::{TotpVerifier, TwoFactorStore};
use user_domain::user::User;

use super::error::TwoFactorError;
use super::lockout::SecondFactorLockout;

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
    /// Counts the wrong codes of the account and locks its second factor.
    pub lockout: SecondFactorLockout,
}

/// Which kind of code was spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consumed {
    /// A TOTP code: its time step is spent.
    Totp,
    /// A recovery code: it is used up.
    RecoveryCode,
}

/// A code that was checked and not yet spent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accepted {
    /// A TOTP code, whose time step is spent already: a replay must count against the pending step
    /// and leave it, and a spent step opens no second session.
    Totp,
    /// The recovery code with this identifier.
    RecoveryCode(String),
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

    /// The time step of `code` when it is a TOTP code of the secret of `user` in the window. The
    /// step is not spent here: the confirmation of a setup stores it with the write that turns the
    /// factor on, so that the same code cannot sign in afterwards (RFC 6238 section 5.2). This is a
    /// deliberate deviation from the PHP service (`verifyTotpForSetupOrFail`), which left the step
    /// to the first sign-in.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::CodeInvalid`] when the code is not six digits, the account has no secret
    /// that decrypts, or the code is not one of the window.
    pub fn verify_for_setup(&self, user: &User, code: &str) -> Result<i64, TwoFactorError> {
        if !is_totp_code(code) {
            return Err(TwoFactorError::CodeInvalid);
        }
        self.accepted_timestep(user, code)
            .ok_or(TwoFactorError::CodeInvalid)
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
        let accepted = self.verify(user, code).await?;
        self.spend(accepted).await
    }

    /// Checks `code` and spends a TOTP time step, but not a recovery code: the caller wins the right
    /// to spend that first (the pending step of a sign-in) and calls [`Self::spend`] only then.
    ///
    /// The wrong codes of the account are counted across every caller (security finding SEC-32):
    /// the one that reaches the limit locks the second factor of the account, and while it is locked
    /// no code is looked at. A correct code forgets the count.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::CodeInvalid`] for a code of neither shape, a wrong code, a time step
    /// that was spent and a recovery code that is unknown or used;
    /// [`TwoFactorError::TooManyAttempts`] while the second factor of the account is locked, and for
    /// the wrong code that locks it; [`TwoFactorError::Failed`] when a store or the hasher fails.
    pub async fn verify(&self, user: &User, code: &str) -> Result<Accepted, TwoFactorError> {
        self.ports.lockout.assert_open(user.id()).await?;
        match self.accept(user, code).await {
            Ok(accepted) => {
                self.ports.lockout.forgiven(user.id()).await;
                Ok(accepted)
            }
            Err(TwoFactorError::CodeInvalid) => Err(self.ports.lockout.refused(user.id()).await?),
            Err(other) => Err(other),
        }
    }

    async fn accept(&self, user: &User, code: &str) -> Result<Accepted, TwoFactorError> {
        if is_totp_code(code) {
            self.consume_totp(user, code).await?;
            Ok(Accepted::Totp)
        } else if is_valid_format(code) {
            self.find_recovery_code(user, code).await
        } else {
            Err(TwoFactorError::CodeInvalid)
        }
    }

    /// Spends a recovery code that [`Self::verify`] accepted, with one conditional write; of any
    /// number of parallel spends of the same code exactly one wins.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::CodeInvalid`] when another request spent the code first;
    /// [`TwoFactorError::Failed`] when a store fails.
    pub async fn spend(&self, accepted: Accepted) -> Result<Consumed, TwoFactorError> {
        let Accepted::RecoveryCode(id) = accepted else {
            return Ok(Consumed::Totp);
        };
        if self
            .ports
            .store
            .mark_recovery_code_used(&id, self.ports.clock.now())
            .await?
        {
            Ok(Consumed::RecoveryCode)
        } else {
            Err(TwoFactorError::CodeInvalid)
        }
    }

    async fn consume_totp(&self, user: &User, code: &str) -> Result<(), TwoFactorError> {
        let timestep = self
            .accepted_timestep(user, code)
            .ok_or(TwoFactorError::CodeInvalid)?;
        if self
            .ports
            .store
            .advance_totp_timestep(&user.id().to_string(), timestep)
            .await?
        {
            Ok(())
        } else {
            Err(TwoFactorError::CodeInvalid)
        }
    }

    async fn find_recovery_code(
        &self,
        user: &User,
        code: &str,
    ) -> Result<Accepted, TwoFactorError> {
        let stored = self
            .ports
            .store
            .find_recovery_codes(&user.id().to_string())
            .await?;
        // The unused hashes are checked side by side (the hasher bounds how many run at once) and
        // the check ends at the first match; the checks that are still waiting are dropped.
        let mut checks: FuturesUnordered<_> = stored
            .iter()
            .filter(|candidate| !candidate.is_used())
            .map(async |candidate| {
                let matched = self.ports.hasher.matches(code, &candidate.code_hash).await;
                (candidate, matched)
            })
            .collect();
        while let Some((candidate, matched)) = checks.next().await {
            if matched? {
                return Ok(Accepted::RecoveryCode(candidate.id.clone()));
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
