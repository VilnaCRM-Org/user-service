//! Revokes the credentials of a user or of a client.
//!
//! Each revocation is one transaction, so a reader never sees the access tokens
//! revoked and the refresh tokens still valid. A refresh token is found by the user or the client
//! that it names itself, and by its access token for a record that predates those columns, so it is
//! revoked even after its access token was reaped or never stored. A transaction stays on one
//! server connection behind a pooler in transaction mode.
//! The access tokens are locked in the order of their identifiers before they are updated, so two
//! revocations cannot wait for each other over them. The refresh tokens are updated in no set
//! order.

use async_trait::async_trait;
use oauth_domain::client::ClientId;
use oauth_domain::repository::{CredentialsRevoker, OAuthStoreError};
use oauth_domain::token::TokenId;
use sqlx::{PgConnection, PgPool};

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
        revoke_user_credentials(&mut transaction, user_identifier).await?;
        transaction.commit().await
    }

    async fn revoke_user_at_client(
        &self,
        user_identifier: &str,
        client: &ClientId,
    ) -> Result<(), sqlx::Error> {
        // The bump commits on its own before the revocation starts: a refresh that reads the
        // generation after it stored its tokens either sees the bump, or the revocation that
        // follows sees its tokens.
        sqlx::query(
            "INSERT INTO oauth2_family_generations (user_identifier, client, generation) \
             VALUES ($1, $2, 1) ON CONFLICT (user_identifier, client) \
             DO UPDATE SET generation = oauth2_family_generations.generation + 1",
        )
        .bind(user_identifier)
        .bind(client.as_str())
        .execute(&self.pool)
        .await?;
        let mut transaction = self.pool.begin().await?;
        revoke_of_user_at_client(&mut transaction, user_identifier, client).await?;
        transaction.commit().await
    }

    async fn generation(
        &self,
        user_identifier: &str,
        client: &ClientId,
    ) -> Result<i64, sqlx::Error> {
        let found: Option<i64> = sqlx::query_scalar(
            "SELECT generation FROM oauth2_family_generations \
             WHERE user_identifier = $1 AND client = $2",
        )
        .bind(user_identifier)
        .bind(client.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(found.unwrap_or_default())
    }

    async fn revoke_code(&self, code: &TokenId) -> Result<(), sqlx::Error> {
        // The marker commits on its own before the revocation starts: a redemption that reads it
        // after it stored its tokens either sees it, or the revocation that follows sees its tokens.
        sqlx::query("UPDATE oauth2_authorization_codes SET replayed = TRUE WHERE identifier = $1")
            .bind(code.as_str())
            .execute(&self.pool)
            .await?;
        let mut transaction = self.pool.begin().await?;
        revoke_of_authorization_code(&mut transaction, code).await?;
        transaction.commit().await
    }

    async fn replayed(&self, code: &TokenId) -> Result<bool, sqlx::Error> {
        let found: Option<bool> = sqlx::query_scalar(
            "SELECT replayed FROM oauth2_authorization_codes WHERE identifier = $1",
        )
        .bind(code.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(found.unwrap_or_default())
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

/// Revokes the credentials of the user `user_identifier` (the e-mail) on `connection`.
///
/// The access tokens, the authorization codes and the refresh tokens go in three statements, so
/// the caller runs them in a transaction: the account deletion calls it in its own, and the
/// credentials that exist when it runs do not outlive the account.
///
/// # Errors
///
/// Returns the error of the database.
pub async fn revoke_user_credentials(
    connection: &mut PgConnection,
    user_identifier: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT 1 FROM oauth2_access_tokens WHERE user_identifier = $1 \
         ORDER BY identifier FOR NO KEY UPDATE",
    )
    .bind(user_identifier)
    .execute(&mut *connection)
    .await?;
    sqlx::query("UPDATE oauth2_access_tokens SET revoked = TRUE WHERE user_identifier = $1")
        .bind(user_identifier)
        .execute(&mut *connection)
        .await?;
    sqlx::query("UPDATE oauth2_authorization_codes SET revoked = TRUE WHERE user_identifier = $1")
        .bind(user_identifier)
        .execute(&mut *connection)
        .await?;
    sqlx::query(
        "UPDATE oauth2_refresh_tokens SET revoked = TRUE WHERE identifier IN \
         (SELECT identifier FROM oauth2_refresh_tokens WHERE user_identifier = $1 \
          UNION \
          SELECT identifier FROM oauth2_refresh_tokens WHERE access_token IN \
          (SELECT identifier FROM oauth2_access_tokens WHERE user_identifier = $1))",
    )
    .bind(user_identifier)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Forgets the family generations of the user `user_identifier` (the e-mail), on `connection`.
///
/// Only for the removal of an account, in its transaction and after [`revoke_user_credentials`]: a
/// missing row reads as generation 0, so the row of a live account is never deleted, by age or
/// otherwise. A refresh or a code exchange that runs at the same time checks its owner again after
/// it stored its tokens, with a read that waits for this transaction. The reuse of a token of an
/// account whose removal has committed writes no row again; one that runs before the commit may
/// still write one.
///
/// # Errors
///
/// Returns the error of the database.
pub async fn forget_family_generations(
    connection: &mut PgConnection,
    user_identifier: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM oauth2_family_generations WHERE user_identifier = $1")
        .bind(user_identifier)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

async fn revoke_of_user_at_client(
    transaction: &mut sqlx::PgTransaction<'_>,
    user_identifier: &str,
    client: &ClientId,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT 1 FROM oauth2_access_tokens WHERE user_identifier = $1 AND client = $2 \
         ORDER BY identifier FOR NO KEY UPDATE",
    )
    .bind(user_identifier)
    .bind(client.as_str())
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "UPDATE oauth2_access_tokens SET revoked = TRUE WHERE user_identifier = $1 AND client = $2",
    )
    .bind(user_identifier)
    .bind(client.as_str())
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "UPDATE oauth2_authorization_codes SET revoked = TRUE \
         WHERE user_identifier = $1 AND client = $2",
    )
    .bind(user_identifier)
    .bind(client.as_str())
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "UPDATE oauth2_refresh_tokens SET revoked = TRUE WHERE \
         (user_identifier = $1 AND client = $2) OR access_token IN \
         (SELECT identifier FROM oauth2_access_tokens WHERE user_identifier = $1 AND client = $2)",
    )
    .bind(user_identifier)
    .bind(client.as_str())
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

/// Revokes the refresh tokens that descend from the code `code` and, through them, their access
/// tokens. A rotated refresh token carries the code of the token it replaced.
async fn revoke_of_authorization_code(
    transaction: &mut sqlx::PgTransaction<'_>,
    code: &TokenId,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT 1 FROM oauth2_access_tokens WHERE identifier IN \
         (SELECT access_token FROM oauth2_refresh_tokens WHERE authorization_code = $1) \
         ORDER BY identifier FOR NO KEY UPDATE",
    )
    .bind(code.as_str())
    .execute(&mut **transaction)
    .await?;
    sqlx::query(
        "UPDATE oauth2_access_tokens SET revoked = TRUE WHERE identifier IN \
         (SELECT access_token FROM oauth2_refresh_tokens WHERE authorization_code = $1)",
    )
    .bind(code.as_str())
    .execute(&mut **transaction)
    .await?;
    sqlx::query("UPDATE oauth2_refresh_tokens SET revoked = TRUE WHERE authorization_code = $1")
        .bind(code.as_str())
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

async fn revoke_of_client(
    transaction: &mut sqlx::PgTransaction<'_>,
    client: &ClientId,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT 1 FROM oauth2_access_tokens WHERE client = $1 \
         ORDER BY identifier FOR NO KEY UPDATE",
    )
    .bind(client.as_str())
    .execute(&mut **transaction)
    .await?;
    sqlx::query("UPDATE oauth2_access_tokens SET revoked = TRUE WHERE client = $1")
        .bind(client.as_str())
        .execute(&mut **transaction)
        .await?;
    sqlx::query("UPDATE oauth2_authorization_codes SET revoked = TRUE WHERE client = $1")
        .bind(client.as_str())
        .execute(&mut **transaction)
        .await?;
    sqlx::query(
        "UPDATE oauth2_refresh_tokens SET revoked = TRUE WHERE client = $1 \
         OR access_token IN \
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

    async fn revoke_for_user_and_client(
        &self,
        user_identifier: &str,
        client: &ClientId,
    ) -> Result<(), OAuthStoreError> {
        self.revoke_user_at_client(user_identifier, client)
            .await
            .map_err(|error| store_failed(&error))
    }
    async fn family_generation(
        &self,
        user_identifier: &str,
        client: &ClientId,
    ) -> Result<i64, OAuthStoreError> {
        self.generation(user_identifier, client)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn revoke_for_authorization_code(&self, code: &TokenId) -> Result<(), OAuthStoreError> {
        self.revoke_code(code)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn authorization_code_replayed(&self, code: &TokenId) -> Result<bool, OAuthStoreError> {
        self.replayed(code)
            .await
            .map_err(|error| store_failed(&error))
    }
}
