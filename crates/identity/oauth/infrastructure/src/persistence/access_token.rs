//! The access tokens in the table `oauth2_access_tokens`.
//!
//! The refresh tokens that name an access token are cleared by the foreign key
//! (`ON DELETE SET NULL`), so removing the expired tokens is one statement.

use std::sync::Arc;

use async_trait::async_trait;
use oauth_domain::repository::{AccessTokenRepository, OAuthStoreError};
use oauth_domain::token::{AccessToken, TokenId};
use shared_domain::Clock;
use sqlx::PgPool;

use super::store_failed;
use super::token_table::{ACCESS_TOKENS, Checked, Record};

/// The access tokens over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgAccessTokenRepository {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

impl PgAccessTokenRepository {
    /// The repository over `pool`, reading the time from `clock`.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self { pool, clock }
    }

    async fn lookup(&self, id: &TokenId) -> Result<Option<AccessToken>, sqlx::Error> {
        let stored = ACCESS_TOKENS.find(&self.pool, id, self.clock.now()).await?;
        stored.map(|row| row.check().map(token_of)).transpose()
    }

    async fn store(&self, token: &AccessToken) -> Result<(), sqlx::Error> {
        let record = Record {
            id: &token.id,
            expiry: token.expiry,
            user_identifier: token.user_identifier.as_deref(),
            revoked: token.revoked,
            scopes: &token.scopes,
            client: &token.client,
        };
        ACCESS_TOKENS.save(&self.pool, record).await
    }

    async fn purge(&self) -> Result<u64, sqlx::Error> {
        ACCESS_TOKENS
            .clear_expired(&self.pool, self.clock.now())
            .await
    }
}

fn token_of(row: Checked) -> AccessToken {
    AccessToken {
        id: row.id,
        expiry: row.expiry,
        user_identifier: row.user_identifier,
        revoked: row.revoked,
        scopes: row.scopes,
        client: row.client,
    }
}

#[async_trait]
impl AccessTokenRepository for PgAccessTokenRepository {
    async fn find(&self, id: &TokenId) -> Result<Option<AccessToken>, OAuthStoreError> {
        self.lookup(id).await.map_err(|error| store_failed(&error))
    }

    async fn save(&self, token: &AccessToken) -> Result<(), OAuthStoreError> {
        self.store(token)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        self.purge().await.map_err(|error| store_failed(&error))
    }
}

#[cfg(test)]
mod tests;
