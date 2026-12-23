//! What a change of the credentials of an account does to its OAuth credentials.
//!
//! The OAuth access tokens, codes and refresh tokens of a user are keyed by the e-mail address. A
//! password reset, a password change, a sign-out of every session and the confirmation of a new
//! address each end every OAuth credential of the account, in the transaction of the change, so
//! that a stolen refresh token stops working with the password or the address it was issued
//! under. The user context cannot name the OAuth tables; this module is the seam that the
//! composition root wires into it. The same transaction first raises the credentials epoch of the
//! account: a token request that stored its tokens afterwards reads the account again, sees the
//! new epoch and revokes them.

use std::sync::Arc;

use oauth_infrastructure::persistence::credentials_revoker::revoke_user_credentials;
use shared_domain::BoxError;
use sqlx::PgConnection;
use user_domain::password_reset::{CredentialResetHook, ResetTransaction};
use user_domain::user::User;
use user_infrastructure::persistence::{
    AccountCredentialsRevoker, CredentialsRevocation, PgResetTransaction, bump_credentials_epoch,
};

/// Revokes the OAuth credentials of a user whose password was reset, in the transaction of the
/// confirmation.
#[derive(Debug, Clone, Copy, Default)]
pub struct OAuthCredentialsReset;

#[async_trait::async_trait]
impl CredentialResetHook for OAuthCredentialsReset {
    async fn reset(
        &self,
        transaction: &mut dyn ResetTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let transaction = PgResetTransaction::of(transaction)
            .ok_or("the password reset does not run on PostgreSQL")?;
        // The address is read again inside the transaction, where the row of the user is locked:
        // the copy of the confirmation was read before it and may name an address that changed.
        let address: Option<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
            .bind(user.id().as_uuid())
            .fetch_optional(transaction.connection())
            .await?;
        if let Some(address) = address {
            bump_credentials_epoch(transaction.connection(), &address).await?;
            revoke_user_credentials(transaction.connection(), &address).await?;
        }
        Ok(())
    }
}

/// Revokes the OAuth credentials of an account on the connection of the transaction of a change
/// of its password, its sessions or its address.
#[derive(Debug, Clone, Copy, Default)]
pub struct OAuthAccountRevoker;

#[async_trait::async_trait]
impl AccountCredentialsRevoker for OAuthAccountRevoker {
    async fn revoke(
        &self,
        connection: &mut PgConnection,
        user_identifier: &str,
    ) -> Result<(), BoxError> {
        bump_credentials_epoch(connection, user_identifier).await?;
        revoke_user_credentials(connection, user_identifier).await?;
        Ok(())
    }
}

/// The revocation of the OAuth credentials, for the stores of the user context.
#[must_use]
pub fn account_revocation() -> CredentialsRevocation {
    CredentialsRevocation::through(Arc::new(OAuthAccountRevoker))
}

#[cfg(test)]
mod tests;
