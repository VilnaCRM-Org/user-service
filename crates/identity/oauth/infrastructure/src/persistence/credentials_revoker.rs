//! Revokes the credentials of a user or of a client.
//!
//! A revocation by user or by code is one transaction, so a reader never sees the access tokens
//! revoked and the refresh tokens still valid. A client can hold more tokens than one statement
//! ends within its time limit, so its revocation disables the client first and then goes in
//! batches, each its own transaction, until nothing is left; one that failed part way is repeated.
//! A refresh token is found by the user or the client
//! that it names itself, so it is revoked even after its access token was reaped or never stored.
//! A record that names neither, because it predates those columns, is found by its access token
//! only: the backfill (20271201000100) copied the names while that one was still there. Such a
//! record whose access token is gone is found neither by user nor by client, and it stays
//! until it expires; a revoked client is disabled, so it cannot redeem it unless it is enabled
//! again. A transaction stays on one server connection behind a pooler in transaction mode.
//! The access tokens are locked in the order of their identifiers before they are updated, so two
//! revocations cannot wait for each other over them. The refresh tokens are updated in no set
//! order.

use async_trait::async_trait;
use oauth_domain::client::ClientId;
use oauth_domain::repository::{CredentialsRevoker, OAuthStoreError};
use oauth_domain::token::TokenId;
use sqlx::{PgConnection, PgPool};

use super::store_failed;

/// How many rows of one kind one statement of a client revocation takes.
const CLIENT_BATCH: i64 = 5_000;

/// Ends a batch of access tokens, locked in the order of their identifiers, and the refresh
/// tokens issued with them.
const REVOKE_TOKENS: [&str; 3] = [
    "SELECT 1 FROM oauth2_access_tokens WHERE identifier = ANY($1) \
     ORDER BY identifier FOR NO KEY UPDATE",
    "UPDATE oauth2_access_tokens SET revoked = TRUE WHERE identifier = ANY($1)",
    "UPDATE oauth2_refresh_tokens SET revoked = TRUE \
     WHERE access_token = ANY($1) AND NOT revoked",
];

/// What the access tokens of a client do not lead to: its codes, and the refresh tokens that name
/// it or whose access token was revoked before.
const REVOKE_REST_OF_CLIENT: [&str; 3] = [
    "WITH picked AS (SELECT identifier FROM oauth2_authorization_codes \
     WHERE client = $1 AND NOT revoked LIMIT $2), \
     ended AS (UPDATE oauth2_authorization_codes SET revoked = TRUE \
     WHERE identifier IN (SELECT identifier FROM picked)) \
     SELECT count(*) FROM picked",
    "WITH picked AS (SELECT identifier FROM oauth2_refresh_tokens \
     WHERE client = $1 AND NOT revoked LIMIT $2), \
     ended AS (UPDATE oauth2_refresh_tokens SET revoked = TRUE \
     WHERE identifier IN (SELECT identifier FROM picked)) \
     SELECT count(*) FROM picked",
    // The statement above ends every token that names the client, so this one looks only at the
    // records that name none.
    "WITH picked AS (SELECT r.identifier FROM oauth2_refresh_tokens r \
     JOIN oauth2_access_tokens a ON a.identifier = r.access_token \
     WHERE r.client IS NULL AND a.client = $1 AND NOT r.revoked LIMIT $2), \
     ended AS (UPDATE oauth2_refresh_tokens SET revoked = TRUE \
     WHERE identifier IN (SELECT identifier FROM picked)) \
     SELECT count(*) FROM picked",
];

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
        let disabled =
            sqlx::query("UPDATE oauth2_clients SET active = FALSE WHERE identifier = $1")
                .bind(client.as_str())
                .execute(&self.pool)
                .await?;
        if disabled.rows_affected() == 0 {
            return Ok(());
        }
        while self.revoke_token_batch(client).await? > 0 {}
        for statement in REVOKE_REST_OF_CLIENT {
            while self.revoke_batch(statement, client).await? > 0 {}
        }
        Ok(())
    }

    /// Revokes one batch of the access tokens of `client` with the refresh tokens issued with them,
    /// and answers how many access tokens it took.
    async fn revoke_token_batch(&self, client: &ClientId) -> Result<usize, sqlx::Error> {
        let mut transaction = self.pool.begin().await?;
        let batch: Vec<String> = sqlx::query_scalar(
            "SELECT identifier FROM oauth2_access_tokens \
             WHERE client = $1 AND NOT revoked LIMIT $2",
        )
        .bind(client.as_str())
        .bind(CLIENT_BATCH)
        .fetch_all(&mut *transaction)
        .await?;
        for statement in REVOKE_TOKENS {
            sqlx::query(statement)
                .bind(&batch)
                .execute(&mut *transaction)
                .await?;
        }
        transaction.commit().await?;
        Ok(batch.len())
    }

    /// Runs one batch of `statement` for `client` and answers how many rows it picked. A picked
    /// row that is gone by the update does not end the run while others remain.
    async fn revoke_batch(
        &self,
        statement: &'static str,
        client: &ClientId,
    ) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar(statement)
            .bind(client.as_str())
            .bind(CLIENT_BATCH)
            .fetch_one(&self.pool)
            .await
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
