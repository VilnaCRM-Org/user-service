//! Revokes the credentials of a user or of a client.
//!
//! Each revocation is one transaction of three statements, so a reader never sees the access tokens
//! revoked and the refresh tokens still valid. A transaction stays on one server connection behind
//! a pooler in transaction mode.

use async_trait::async_trait;
use oauth_domain::client::ClientId;
use oauth_domain::repository::{CredentialsRevoker, OAuthStoreError};
use sqlx::PgPool;

use super::store_failed;

/// The revoker over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgCredentialsRevoker {
    pool: PgPool,
}

impl PgCredentialsRevoker {
    /// The revoker over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn revoke_user(&self, user_identifier: &str) -> Result<(), sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("UPDATE oauth2_access_tokens SET revoked = TRUE WHERE user_identifier = $1")
            .bind(user_identifier)
            .execute(&mut *transaction)
            .await?;
        sqlx::query(
            "UPDATE oauth2_authorization_codes SET revoked = TRUE WHERE user_identifier = $1",
        )
        .bind(user_identifier)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "UPDATE oauth2_refresh_tokens SET revoked = TRUE WHERE access_token IN \
             (SELECT identifier FROM oauth2_access_tokens WHERE user_identifier = $1)",
        )
        .bind(user_identifier)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await
    }

    async fn revoke_client(&self, client: &ClientId) -> Result<(), sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let known = sqlx::query("SELECT 1 FROM oauth2_clients WHERE identifier = $1")
            .bind(client.as_str())
            .fetch_optional(&mut *transaction)
            .await?
            .is_some();
        if known {
            revoke_of_client(&mut transaction, client).await?;
        }
        transaction.commit().await
    }
}

async fn revoke_of_client(
    transaction: &mut sqlx::PgTransaction<'_>,
    client: &ClientId,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE oauth2_access_tokens SET revoked = TRUE WHERE client = $1")
        .bind(client.as_str())
        .execute(&mut **transaction)
        .await?;
    sqlx::query("UPDATE oauth2_authorization_codes SET revoked = TRUE WHERE client = $1")
        .bind(client.as_str())
        .execute(&mut **transaction)
        .await?;
    sqlx::query(
        "UPDATE oauth2_refresh_tokens SET revoked = TRUE WHERE access_token IN \
         (SELECT identifier FROM oauth2_access_tokens WHERE client = $1)",
    )
    .bind(client.as_str())
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

#[async_trait]
impl CredentialsRevoker for PgCredentialsRevoker {
    async fn revoke_for_user(&self, user_identifier: &str) -> Result<(), OAuthStoreError> {
        self.revoke_user(user_identifier)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn revoke_for_client(&self, client: &ClientId) -> Result<(), OAuthStoreError> {
        self.revoke_client(client)
            .await
            .map_err(|error| store_failed(&error))
    }
}
