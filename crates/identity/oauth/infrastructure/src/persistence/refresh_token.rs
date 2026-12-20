//! The refresh tokens in the table `oauth2_refresh_tokens`.

use std::sync::Arc;

use async_trait::async_trait;
use oauth_domain::client::ClientId;
use oauth_domain::repository::{OAuthStoreError, RefreshTokenRepository};
use oauth_domain::token::{RefreshToken, TokenId};
use shared_domain::Clock;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row as _};
use time::OffsetDateTime;

use super::{column_time, instant, store_failed, stored_invalid};

/// The refresh tokens over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgRefreshTokenRepository {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

/// A row as it was read, before the model checks it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stored {
    identifier: String,
    expiry: OffsetDateTime,
    revoked: bool,
    access_token: Option<String>,
    client: Option<String>,
    user_identifier: Option<String>,
    authorization_code: Option<String>,
}

impl Stored {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            identifier: row.try_get("identifier")?,
            expiry: row.try_get("expiry")?,
            revoked: row.try_get("revoked")?,
            access_token: row.try_get("access_token")?,
            client: row.try_get("client")?,
            user_identifier: row.try_get("user_identifier")?,
            authorization_code: row.try_get("authorization_code")?,
        })
    }

    fn check(self) -> Result<RefreshToken, sqlx::Error> {
        Ok(RefreshToken {
            id: TokenId::parse(&self.identifier).map_err(stored_invalid)?,
            expiry: instant(self.expiry),
            revoked: self.revoked,
            access_token: self
                .access_token
                .as_deref()
                .map(TokenId::parse)
                .transpose()
                .map_err(stored_invalid)?,
            client: self
                .client
                .as_deref()
                .map(ClientId::parse)
                .transpose()
                .map_err(stored_invalid)?,
            user_identifier: self.user_identifier,
            authorization_code: self
                .authorization_code
                .as_deref()
                .map(TokenId::parse)
                .transpose()
                .map_err(stored_invalid)?,
        })
    }
}

impl PgRefreshTokenRepository {
    /// The repository over `pool`, reading the time from `clock`.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self { pool, clock }
    }

    async fn lookup(&self, id: &TokenId) -> Result<Option<RefreshToken>, sqlx::Error> {
        let row = sqlx::query(
            "SELECT identifier, expiry, revoked, access_token, client, user_identifier, \
             authorization_code FROM oauth2_refresh_tokens WHERE identifier = $1 AND expiry > $2",
        )
        .bind(id.as_str())
        .bind(column_time(self.clock.now()))
        .fetch_optional(&self.pool)
        .await?;
        let stored = row.as_ref().map(Stored::from_row).transpose()?;
        stored.map(Stored::check).transpose()
    }

    async fn store(&self, token: &RefreshToken) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO oauth2_refresh_tokens \
             (identifier, expiry, revoked, access_token, client, user_identifier, \
             authorization_code) VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (identifier) DO UPDATE SET expiry = EXCLUDED.expiry, \
             revoked = EXCLUDED.revoked, access_token = EXCLUDED.access_token, \
             client = EXCLUDED.client, user_identifier = EXCLUDED.user_identifier, \
             authorization_code = EXCLUDED.authorization_code",
        )
        .bind(token.id.as_str())
        .bind(column_time(token.expiry))
        .bind(token.revoked)
        .bind(token.access_token.as_ref().map(TokenId::as_str))
        .bind(token.client.as_ref().map(ClientId::as_str))
        .bind(token.user_identifier.as_deref())
        .bind(token.authorization_code.as_ref().map(TokenId::as_str))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn mark_revoked(&self, id: &TokenId) -> Result<bool, sqlx::Error> {
        let updated = sqlx::query(
            "UPDATE oauth2_refresh_tokens SET revoked = TRUE \
             WHERE identifier = $1 AND expiry > $2 AND revoked = FALSE",
        )
        .bind(id.as_str())
        .bind(column_time(self.clock.now()))
        .execute(&self.pool)
        .await?;
        Ok(updated.rows_affected() == 1)
    }

    async fn purge(&self) -> Result<u64, sqlx::Error> {
        let cleared = sqlx::query("DELETE FROM oauth2_refresh_tokens WHERE expiry < $1")
            .bind(column_time(self.clock.now()))
            .execute(&self.pool)
            .await?;
        Ok(cleared.rows_affected())
    }
}

#[async_trait]
impl RefreshTokenRepository for PgRefreshTokenRepository {
    async fn find(&self, id: &TokenId) -> Result<Option<RefreshToken>, OAuthStoreError> {
        self.lookup(id).await.map_err(|error| store_failed(&error))
    }

    async fn save(&self, token: &RefreshToken) -> Result<(), OAuthStoreError> {
        self.store(token)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn revoke(&self, id: &TokenId) -> Result<bool, OAuthStoreError> {
        self.mark_revoked(id)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        self.purge().await.map_err(|error| store_failed(&error))
    }
}

#[cfg(test)]
mod tests;
