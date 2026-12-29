//! The confirmation of an account and the resend of its mail over PostgreSQL.
//!
//! Both are one transaction. A confirmation deletes the token with one conditional statement whose
//! affected-row count is the answer, so two requests with one token confirm once; the account and
//! its events are written only when the delete found the token. A resend replaces the token with
//! one conditional statement too: it succeeds only when the token of the user is still the one the
//! resend was decided against, and writes the intent of the mail in the same transaction.

use std::sync::Arc;
use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::{Clock, Uuid};
use shared_infrastructure::mail::MailOutbox;
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::confirmation::{
    ConfirmationStore, ConfirmationToken, Consumption, MailedWriteError, Replacement,
};
use user_domain::user::UserRepositoryError;

use super::confirmation_tokens::quota_refused;
use super::signup_mail_quota::SignupMailQuota;
use super::users;
use crate::cache::CachedUserRepository;

const BY_HASH: &str = "SELECT token_hash, user_id, email, times_sent, allowed_to_send_after, \
    expires_at FROM confirmation_tokens WHERE token_hash = $1::bpchar";

const BY_USER: &str = "SELECT token_hash, user_id, email, times_sent, allowed_to_send_after, \
    expires_at FROM confirmation_tokens WHERE user_id = $1";

/// The confirmation tokens over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgConfirmationStore {
    pool: PgPool,
    cache: CachedUserRepository,
    mail: MailOutbox,
    clock: Arc<dyn Clock>,
    quota: SignupMailQuota,
}

impl PgConfirmationStore {
    /// The store over `pool`; `cache` forgets the keys of a confirmed account once it is committed,
    /// `mail` writes the intents and `clock` says when they are due.
    #[must_use]
    pub fn new(
        pool: PgPool,
        cache: CachedUserRepository,
        mail: MailOutbox,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            pool,
            cache,
            mail,
            clock,
            quota: SignupMailQuota::default(),
        }
    }

    /// The same store within the daily `quota` of the sign-up mails; without it there is no limit.
    #[must_use]
    pub const fn with_signup_mail_quota(mut self, quota: SignupMailQuota) -> Self {
        self.quota = quota;
        self
    }

    async fn one(
        &self,
        statement: &'static str,
        key: &str,
    ) -> Result<Option<ConfirmationToken>, UserRepositoryError> {
        sqlx::query(statement)
            .bind(key)
            .fetch_optional(&self.pool)
            .await
            .and_then(|row| row.as_ref().map(token_of).transpose())
            .map_err(unavailable_sql)
    }

    async fn delete(
        connection: &mut PgConnection,
        consumption: &Consumption,
    ) -> Result<bool, sqlx::Error> {
        // `users.id` is compared as a uuid, so the lookup uses its primary key. A user id that is not
        // a canonical uuid has no account and matches nothing; a bare cast would raise an error on it.
        sqlx::query(
            "DELETE FROM confirmation_tokens WHERE token_hash = $1::bpchar AND expires_at > $2 \
             AND EXISTS (SELECT 1 FROM users WHERE users.id = CASE WHEN confirmation_tokens.user_id \
             ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
             THEN confirmation_tokens.user_id::uuid END \
             AND users.email = confirmation_tokens.email)",
        )
        .bind(&consumption.token_hash)
        .bind(OffsetDateTime::from(consumption.now))
        .execute(connection)
        .await
        .map(|deleted| deleted.rows_affected() == 1)
    }

    async fn consume_token(&self, consumption: &Consumption) -> Result<bool, UserRepositoryError> {
        let mut work = UnitOfWork::begin(&self.pool)
            .await
            .map_err(unavailable_sql)?;
        if !Self::delete(work.connection(), consumption)
            .await
            .map_err(unavailable_sql)?
        {
            work.rollback().await.map_err(unavailable_sql)?;
            return Ok(false);
        }
        // Only the flag changes: the user was read before this transaction, and writing the whole row
        // back would undo a password or two-factor change that was made in between.
        users::confirm_on(work.connection(), consumption.user.id())
            .await
            .map_err(unavailable_sql)?;
        outbox::append(work.connection(), &consumption.outbox)
            .await
            .map_err(unavailable_sql)?;
        work.commit().await.map_err(unavailable_sql)?;
        self.cache.forget(&consumption.user, None).await;
        Ok(true)
    }

    async fn swap(
        connection: &mut PgConnection,
        replacement: &Replacement,
    ) -> Result<bool, sqlx::Error> {
        let next = &replacement.next;
        let Some(previous) = &replacement.previous else {
            return Self::insert_first(connection, next).await;
        };
        sqlx::query(
            "UPDATE confirmation_tokens SET token_hash = $1, email = $2, times_sent = $3, \
             allowed_to_send_after = $4, expires_at = $5 WHERE user_id = $6 AND token_hash = $7::bpchar",
        )
        .bind(&next.token_hash)
        .bind(&next.email)
        .bind(i32::try_from(next.times_sent).unwrap_or(i32::MAX))
        .bind(OffsetDateTime::from(next.allowed_to_send_after))
        .bind(OffsetDateTime::from(next.expires_at))
        .bind(next.user_id.to_string())
        .bind(&previous.token_hash)
        .execute(connection)
        .await
        .map(|updated| updated.rows_affected() == 1)
    }

    async fn insert_first(
        connection: &mut PgConnection,
        next: &ConfirmationToken,
    ) -> Result<bool, sqlx::Error> {
        // The unique user decides the race of two first tokens: the loser inserts nothing.
        sqlx::query(
            "INSERT INTO confirmation_tokens (token_hash, user_id, email, times_sent, \
             allowed_to_send_after, expires_at) VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (user_id) DO NOTHING",
        )
        .bind(&next.token_hash)
        .bind(next.user_id.to_string())
        .bind(&next.email)
        .bind(i32::try_from(next.times_sent).unwrap_or(i32::MAX))
        .bind(OffsetDateTime::from(next.allowed_to_send_after))
        .bind(OffsetDateTime::from(next.expires_at))
        .execute(connection)
        .await
        .map(|inserted| inserted.rows_affected() == 1)
    }

    async fn replace_token(&self, replacement: &Replacement) -> Result<bool, MailedWriteError> {
        let mut work = UnitOfWork::begin(&self.pool)
            .await
            .map_err(unavailable_sql)?;
        if !Self::swap(work.connection(), replacement)
            .await
            .map_err(unavailable_sql)?
        {
            work.rollback().await.map_err(unavailable_sql)?;
            return Ok(false);
        }
        self.mail
            .append(
                work.connection(),
                &replacement.mails,
                &replacement.next.user_id.to_string(),
                self.clock.now(),
            )
            .await
            .map_err(|error| unavailable(&error))?;
        self.quota
            .take(work.connection(), replacement.mails.len(), self.clock.now())
            .await
            .map_err(quota_refused)?;
        work.commit().await.map_err(unavailable_sql)?;
        Ok(true)
    }
}

/// Reads a row of `confirmation_tokens`.
fn token_of(row: &PgRow) -> Result<ConfirmationToken, sqlx::Error> {
    let user_id: String = row.try_get("user_id")?;
    let times_sent: i32 = row.try_get("times_sent")?;
    Ok(ConfirmationToken {
        token_hash: row.try_get("token_hash")?,
        user_id: Uuid::parse(&user_id).map_err(super::decode)?,
        email: row.try_get("email")?,
        times_sent: u32::try_from(times_sent).unwrap_or(0),
        allowed_to_send_after: SystemTime::from(
            row.try_get::<OffsetDateTime, _>("allowed_to_send_after")?,
        ),
        expires_at: SystemTime::from(row.try_get::<OffsetDateTime, _>("expires_at")?),
    })
}

fn unavailable(error: &dyn std::error::Error) -> UserRepositoryError {
    tracing::warn!(%error, "a confirmation token could not be read or written");
    UserRepositoryError::Unavailable
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the function is the argument of `map_err`, which hands the error over by value"
)]
fn unavailable_sql(error: sqlx::Error) -> UserRepositoryError {
    unavailable(&error)
}

#[async_trait]
impl ConfirmationStore for PgConfirmationStore {
    async fn find_by_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<ConfirmationToken>, UserRepositoryError> {
        self.one(BY_HASH, token_hash).await
    }

    async fn find_by_user(
        &self,
        user_id: Uuid,
    ) -> Result<Option<ConfirmationToken>, UserRepositoryError> {
        self.one(BY_USER, &user_id.to_string()).await
    }

    async fn consume(&self, consumption: &Consumption) -> Result<bool, UserRepositoryError> {
        self.consume_token(consumption).await
    }

    async fn replace(&self, replacement: &Replacement) -> Result<bool, MailedWriteError> {
        self.replace_token(replacement).await
    }
}
