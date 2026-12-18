//! The authorization codes in the table `oauth2_authorization_codes`.

use std::sync::Arc;

use async_trait::async_trait;
use oauth_domain::code::AuthorizationCode;
use oauth_domain::repository::{AuthorizationCodeRepository, OAuthStoreError};
use oauth_domain::token::TokenId;
use shared_domain::Clock;
use sqlx::PgPool;

use super::store_failed;
use super::token_table::{AUTHORIZATION_CODES, Checked, Record};

/// The authorization codes over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgAuthorizationCodeRepository {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

impl PgAuthorizationCodeRepository {
    /// The repository over `pool`, reading the time from `clock`.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self { pool, clock }
    }

    async fn lookup(&self, id: &TokenId) -> Result<Option<AuthorizationCode>, sqlx::Error> {
        let stored = AUTHORIZATION_CODES
            .find(&self.pool, id, self.clock.now())
            .await?;
        stored.map(|row| row.check().map(code_of)).transpose()
    }

    async fn store(&self, code: &AuthorizationCode) -> Result<(), sqlx::Error> {
        let record = Record {
            id: &code.id,
            expiry: code.expiry,
            user_identifier: code.user_identifier.as_deref(),
            revoked: code.revoked,
            scopes: &code.scopes,
            client: &code.client,
        };
        AUTHORIZATION_CODES.save(&self.pool, record).await
    }

    async fn mark_revoked(&self, id: &TokenId) -> Result<bool, sqlx::Error> {
        AUTHORIZATION_CODES
            .revoke(&self.pool, id, self.clock.now())
            .await
    }

    async fn purge(&self) -> Result<u64, sqlx::Error> {
        AUTHORIZATION_CODES
            .clear_expired(&self.pool, self.clock.now())
            .await
    }
}

fn code_of(row: Checked) -> AuthorizationCode {
    AuthorizationCode {
        id: row.id,
        expiry: row.expiry,
        user_identifier: row.user_identifier,
        revoked: row.revoked,
        scopes: row.scopes,
        client: row.client,
    }
}

#[async_trait]
impl AuthorizationCodeRepository for PgAuthorizationCodeRepository {
    async fn find(&self, id: &TokenId) -> Result<Option<AuthorizationCode>, OAuthStoreError> {
        self.lookup(id).await.map_err(|error| store_failed(&error))
    }

    async fn save(&self, code: &AuthorizationCode) -> Result<(), OAuthStoreError> {
        self.store(code).await.map_err(|error| store_failed(&error))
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
