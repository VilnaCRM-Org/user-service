//! What a password reset does to the second factor of an account that was never confirmed.
//!
//! A second factor is set up only on a confirmed account, but an account that is still
//! unconfirmed may hold one that was stored before that rule (SEC-02). Whoever registered the
//! address could have chosen it, and the owner who resets the password must not inherit it, so
//! the reset removes the secret, the time step and the recovery codes, in the transaction of the
//! confirmation (the reset itself ends the steps that wait for a code, with the sessions). A confirmed account keeps its second factor.

use async_trait::async_trait;
use shared_domain::BoxError;
use user_domain::password_reset::{CredentialResetHook, ResetTransaction};
use user_domain::user::User;

use super::PgResetTransaction;

/// Removes the second factor of an unconfirmed account whose password was reset, in the
/// transaction of the confirmation.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnconfirmedTwoFactorReset;

#[async_trait]
impl CredentialResetHook for UnconfirmedTwoFactorReset {
    async fn reset(
        &self,
        transaction: &mut dyn ResetTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let transaction = PgResetTransaction::of(transaction)
            .ok_or("the password reset does not run on PostgreSQL")?;
        if user.is_confirmed() {
            return Ok(());
        }
        sqlx::query(
            "WITH codes AS (DELETE FROM recovery_codes WHERE user_id = $2) \
             UPDATE users SET two_factor_enabled = FALSE, two_factor_secret = NULL, \
             last_accepted_totp_timestep = NULL WHERE id = $1::uuid",
        )
        .bind(user.id().to_string())
        .bind(user.id().to_string())
        .execute(transaction.connection())
        .await?;
        Ok(())
    }
}
