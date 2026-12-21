//! The `confirmation_tokens` table, the currency check of the confirmation mail and the store of a
//! registration.
//!
//! A registration is one transaction: the account, its token, the outbox row of `UserRegistered`
//! and the intent of the confirmation mail are all written or none is. A mail whose token is gone
//! or expired, or was issued for another address than the one the account has now, is not current
//! and the relay does not send it.

use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::Clock;
use shared_domain::port::mail::{CurrencyCheck, CurrencyError, TokenReference};
use shared_infrastructure::mail::MailOutbox;
use shared_infrastructure::persistence::UnitOfWork;
use shared_infrastructure::persistence::outbox;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use user_domain::confirmation::{ConfirmationToken, Registration, RegistrationStore};
use user_domain::user::{SavedUser, User, UserRepositoryError};

use super::users::PgUserRepository;
use crate::cache::CachedUserRepository;

/// Inserts the token on `connection`, so that it shares the transaction of the account.
///
/// # Errors
///
/// The error of the database, among them the violation of the unique digest or user.
pub async fn insert(
    connection: &mut PgConnection,
    token: &ConfirmationToken,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO confirmation_tokens (token_hash, user_id, email, times_sent, \
         allowed_to_send_after, expires_at) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(&token.token_hash)
    .bind(token.user_id.to_string())
    .bind(&token.email)
    .bind(i32::try_from(token.times_sent).unwrap_or(i32::MAX))
    .bind(OffsetDateTime::from(token.allowed_to_send_after))
    .bind(OffsetDateTime::from(token.expires_at))
    .execute(connection)
    .await
    .map(|_inserted| ())
}

/// The confirmation tokens over PostgreSQL, as the currency check of the mail relay.
#[derive(Debug, Clone)]
pub struct PgConfirmationTokens {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

impl PgConfirmationTokens {
    /// The check over `pool`; `clock` says what has expired.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self { pool, clock }
    }

    /// Whether a token with the digest exists, has not expired and was issued for the address the
    /// account has now.
    async fn current(&self, token_hash: &str) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM confirmation_tokens AS token \
             JOIN users ON users.id = \
                 (CASE WHEN token.user_id ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
                  THEN token.user_id::uuid END) \
             AND users.email = token.email \
             WHERE token.token_hash = $1::bpchar AND token.expires_at > $2)",
        )
        .bind(token_hash)
        .bind(OffsetDateTime::from(self.clock.now()))
        .fetch_one(&self.pool)
        .await
    }
}

#[async_trait]
impl CurrencyCheck for PgConfirmationTokens {
    async fn is_current(&self, token: &TokenReference) -> Result<bool, CurrencyError> {
        self.current(&token.hash).await.map_err(|error| {
            tracing::warn!(%error, "the confirmation tokens could not be read");
            CurrencyError::Store
        })
    }
}

/// Stores registrations over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgRegistrationStore {
    pool: PgPool,
    users: PgUserRepository,
    cache: CachedUserRepository,
    mail: MailOutbox,
    clock: Arc<dyn Clock>,
}

impl PgRegistrationStore {
    /// The store over `pool`; `cache` forgets the keys of the new account once it is committed and
    /// `mail` writes the intents.
    #[must_use]
    pub fn new(
        pool: PgPool,
        cache: CachedUserRepository,
        mail: MailOutbox,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            users: PgUserRepository::new(pool.clone()),
            pool,
            cache,
            mail,
            clock,
        }
    }

    /// Writes one registration on the connection of a transaction and returns what the account
    /// save replaced, for the cache.
    pub(super) async fn write(
        &self,
        connection: &mut PgConnection,
        registration: &Registration,
    ) -> Result<SavedUser, UserRepositoryError> {
        let saved = self.users.save_on(connection, &registration.user).await?;
        insert(connection, &registration.token)
            .await
            .map_err(unavailable)?;
        outbox::append(connection, &registration.outbox)
            .await
            .map_err(unavailable)?;
        self.mail
            .append(
                connection,
                &registration.mails,
                &registration.user.id().to_string(),
                self.clock.now(),
            )
            .await
            .map_err(unavailable)?;
        Ok(saved)
    }

    /// Forgets the cache keys of a committed account.
    pub(super) async fn forget(&self, user: &User, saved: &SavedUser) {
        self.cache
            .forget(user, saved.previous_email.as_deref())
            .await;
    }

    /// The outbox of the mails, for the batch store.
    pub(super) const fn mail(&self) -> &MailOutbox {
        &self.mail
    }

    /// The time of the clock of the store.
    pub(super) fn now(&self) -> std::time::SystemTime {
        self.clock.now()
    }

    /// The pool the store opens its transactions on.
    pub(super) const fn pool(&self) -> &PgPool {
        &self.pool
    }

    async fn store(&self, registration: &Registration) -> Result<(), UserRepositoryError> {
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        let saved = self.write(work.connection(), registration).await?;
        work.commit().await.map_err(unavailable)?;
        self.forget(&registration.user, &saved).await;
        Ok(())
    }
}

pub(super) fn unavailable(error: impl std::error::Error) -> UserRepositoryError {
    tracing::warn!(%error, "a registration could not be stored");
    UserRepositoryError::Unavailable
}

#[async_trait]
impl RegistrationStore for PgRegistrationStore {
    async fn register(&self, registration: &Registration) -> Result<(), UserRepositoryError> {
        self.store(registration).await
    }

    async fn register_all(
        &self,
        registrations: &[Registration],
    ) -> Result<(), UserRepositoryError> {
        super::users_batch::store_all(self, registrations).await
    }
}
