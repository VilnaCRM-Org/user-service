//! The hook that revokes the credentials that another context keyed by the e-mail of the account.
//!
//! The OAuth server stores its tokens by the e-mail address of the user, which this context must
//! not know about. A change that must end every credential of the account (a new password, a
//! sign-out of every session, a new e-mail address) calls the revoker that the composition root
//! hands in, on the connection of its own transaction, so that the revocation commits with the
//! change and never without it.

use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::BoxError;
use sqlx::PgConnection;

/// Revokes the credentials of the account named by `user_identifier` (the e-mail address).
#[async_trait]
pub trait AccountCredentialsRevoker: std::fmt::Debug + Send + Sync {
    /// Revokes the credentials on `connection`, which belongs to the transaction of the caller.
    ///
    /// # Errors
    ///
    /// The error of the store; the caller rolls its transaction back.
    async fn revoke(
        &self,
        connection: &mut PgConnection,
        user_identifier: &str,
    ) -> Result<(), BoxError>;
}

/// The revoker a store calls, or nothing when the store keeps no such credentials.
#[derive(Debug, Clone)]
pub struct CredentialsRevocation {
    revoker: Option<Arc<dyn AccountCredentialsRevoker>>,
}

impl CredentialsRevocation {
    /// No revocation: the store keeps no credentials of other contexts.
    #[must_use]
    pub const fn none() -> Self {
        Self { revoker: None }
    }

    /// The revocation through `revoker`.
    #[must_use]
    pub fn through(revoker: Arc<dyn AccountCredentialsRevoker>) -> Self {
        Self {
            revoker: Some(revoker),
        }
    }

    /// Revokes the credentials of `user_identifier` on `connection`; does nothing without a revoker.
    ///
    /// # Errors
    ///
    /// The error of the revoker.
    pub async fn revoke(
        &self,
        connection: &mut PgConnection,
        user_identifier: &str,
    ) -> Result<(), BoxError> {
        match &self.revoker {
            Some(revoker) => revoker.revoke(connection, user_identifier).await,
            None => Ok(()),
        }
    }
}
