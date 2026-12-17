//! The port of the recovery-code table and of the TOTP replay guard.
//!
//! Both guards are one conditional write whose result says who won, so of any number of parallel
//! attempts with the same code exactly one succeeds.

use std::time::SystemTime;

use shared_domain::{Classified, ErrorClass};

use super::recovery_code::RecoveryCode;

/// The store could not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the two-factor store is unavailable")]
pub struct TwoFactorStoreError;

impl Classified for TwoFactorStoreError {
    fn class(&self) -> ErrorClass {
        ErrorClass::Transient
    }
}

/// Stores recovery codes and advances the accepted TOTP time step of a user.
#[async_trait::async_trait]
pub trait TwoFactorStore: std::fmt::Debug + Send + Sync {
    /// Replaces every recovery code of `user_id` with `codes` in one transaction, so a reader
    /// sees the old batch or the new one and never a mix.
    ///
    /// # Errors
    ///
    /// [`TwoFactorStoreError`] when the store fails.
    async fn replace_recovery_codes(
        &self,
        user_id: &str,
        codes: &[RecoveryCode],
    ) -> Result<(), TwoFactorStoreError>;

    /// Every recovery code of `user_id`, spent or not.
    ///
    /// # Errors
    ///
    /// [`TwoFactorStoreError`] when the store fails.
    async fn find_recovery_codes(
        &self,
        user_id: &str,
    ) -> Result<Vec<RecoveryCode>, TwoFactorStoreError>;

    /// How many recovery codes of `user_id` are unused.
    ///
    /// # Errors
    ///
    /// [`TwoFactorStoreError`] when the store fails.
    async fn count_unused_recovery_codes(&self, user_id: &str) -> Result<u64, TwoFactorStoreError>;

    /// Spends the code `id` unless it is spent already; answers whether this call spent it.
    ///
    /// # Errors
    ///
    /// [`TwoFactorStoreError`] when the store fails.
    async fn mark_recovery_code_used(
        &self,
        id: &str,
        used_at: SystemTime,
    ) -> Result<bool, TwoFactorStoreError>;

    /// Deletes every recovery code of `user_id`; answers how many were deleted.
    ///
    /// # Errors
    ///
    /// [`TwoFactorStoreError`] when the store fails.
    async fn delete_recovery_codes(&self, user_id: &str) -> Result<u64, TwoFactorStoreError>;

    /// Records `timestep` as the last accepted one unless it is at or below the recorded one;
    /// answers whether this call recorded it. Of parallel checks of one code, one wins.
    ///
    /// # Errors
    ///
    /// [`TwoFactorStoreError`] when the store fails.
    async fn advance_totp_timestep(
        &self,
        user_id: &str,
        timestep: i64,
    ) -> Result<bool, TwoFactorStoreError>;
}

#[cfg(test)]
mod tests;
