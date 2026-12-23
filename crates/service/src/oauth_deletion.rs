//! What a user deletion does to the OAuth credentials of the user.
//!
//! The access tokens, the authorization codes and the refresh tokens that were issued to the user
//! are revoked in the transaction that removes the account. That covers the rows that exist when
//! the statements run; a refresh or a code exchange that stores its tokens afterwards finds the
//! removal when it asks for its owner again (`oauth_application::grant`). The rows stay until they
//! expire, like the tokens of a removed client. The generations of the refresh-token families of the user are deleted with the
//! account: nothing of a removed account is refreshed again.

use oauth_infrastructure::persistence::credentials_revoker::{
    forget_family_generations, revoke_user_credentials,
};
use shared_domain::BoxError;
use user_domain::deletion::{DeletionTransaction, UserDeletionCleanup};
use user_domain::user::User;
use user_infrastructure::persistence::account_removal::PgDeletionTransaction;

/// Revokes the OAuth credentials of the deleted user, who is named by the e-mail address, as in
/// the access tokens.
#[derive(Debug, Clone, Copy, Default)]
pub struct OAuthCredentialsCleanup;

#[async_trait::async_trait]
impl UserDeletionCleanup for OAuthCredentialsCleanup {
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let transaction = PgDeletionTransaction::of(transaction)
            .ok_or("the deletion does not run on PostgreSQL")?;
        revoke_user_credentials(transaction.connection(), user.email()).await?;
        forget_family_generations(transaction.connection(), user.email()).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
