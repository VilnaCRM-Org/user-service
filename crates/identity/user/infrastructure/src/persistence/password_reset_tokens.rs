//! The `password_reset_tokens` table, the currency check of the reset mail, the store of a
//! request and the cleanup of a deleted account.
//!
//! A request is one transaction: the token, the outbox rows of its two events and the intent of
//! the reset mail are all written or none is. A mail whose token is gone, used or expired, or
//! whose user no longer exists, is not current and the relay does not send it. A token is
//! single-use: [`consume`] takes it with one conditional update, so of several parallel
//! confirmations exactly one wins.

use std::sync::Arc;
use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::port::mail::{CurrencyCheck, CurrencyError, TokenReference};
use shared_domain::{BoxError, Clock, Uuid};
use shared_infrastructure::mail::MailOutbox;
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::deletion::{DeletionTransaction, UserDeletionCleanup};
use user_domain::password_reset::{
    PasswordResetIssue, PasswordResetStore, PasswordResetStoreError, PasswordResetToken,
};
use user_domain::user::User;

use super::account_removal::PgDeletionTransaction;

/// Inserts the token on `connection`, so that it shares the transaction of its events and mail.
///
/// # Errors
///
/// The error of the database, among them the violation of the unique digest.
pub async fn insert(
    connection: &mut PgConnection,
    token: &PasswordResetToken,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO password_reset_tokens (token_hash, user_id, expires_at, created_at, is_used) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&token.token_hash)
    .bind(token.user_id.to_string())
    .bind(OffsetDateTime::from(token.expires_at))
    .bind(OffsetDateTime::from(token.created_at))
    .bind(token.is_used)
    .execute(connection)
    .await
    .map(|_inserted| ())
}

/// The token with the digest `token_hash`, used and expired ones included.
///
/// # Errors
///
/// The error of the database, or a decode error for a row whose user is not an identifier.
pub async fn find(
    connection: &mut PgConnection,
    token_hash: &str,
) -> Result<Option<PasswordResetToken>, sqlx::Error> {
    sqlx::query(
        "SELECT token_hash, user_id, expires_at, created_at, is_used \
         FROM password_reset_tokens WHERE token_hash = $1::bpchar",
    )
    .bind(token_hash)
    .fetch_optional(connection)
    .await?
    .map(|row| token_of(&row))
    .transpose()
}

fn token_of(row: &PgRow) -> Result<PasswordResetToken, sqlx::Error> {
    let user_id: String = row.try_get("user_id")?;
    let expires_at: OffsetDateTime = row.try_get("expires_at")?;
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    Ok(PasswordResetToken {
        token_hash: row.try_get::<String, _>("token_hash")?,
        user_id: Uuid::parse(&user_id).map_err(super::decode)?,
        created_at: created_at.into(),
        expires_at: expires_at.into(),
        is_used: row.try_get("is_used")?,
    })
}

/// Takes the token with the digest `token_hash` for good, when it exists, has not been used and
/// has not expired at `now`, and answers the user it belongs to.
///
/// One conditional update does the check and the mark, so a token is taken once however many
/// confirmations race for it; a token that is unknown, used or expired answers `None` and changes
/// nothing. The caller reads the row first with [`find`] when it must tell those cases apart.
///
/// # Errors
///
/// The error of the database.
pub async fn consume(
    connection: &mut PgConnection,
    token_hash: &str,
    now: SystemTime,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>(
        "UPDATE password_reset_tokens SET is_used = TRUE \
         WHERE token_hash = $1::bpchar AND is_used = FALSE AND expires_at >= $2 RETURNING user_id",
    )
    .bind(token_hash)
    .bind(OffsetDateTime::from(now))
    .fetch_optional(connection)
    .await
}

/// Spends every reset token of the user `user_id` that is still unused, on `connection`, and
/// answers how many it spent.
///
/// A token is marked used and not deleted, as [`consume`] does, so a later confirmation reads it as
/// already used and the reaper removes it once it has expired. Every transaction that changes the
/// credentials or the address of an account calls it, so that a reset mail issued before the change
/// cannot be used after it.
///
/// # Errors
///
/// The error of the database.
pub async fn invalidate_for_user(
    connection: &mut PgConnection,
    user_id: &str,
) -> Result<u64, sqlx::Error> {
    sqlx::query(
        "UPDATE password_reset_tokens SET is_used = TRUE WHERE user_id = $1 AND is_used = FALSE",
    )
    .bind(user_id)
    .execute(connection)
    .await
    .map(|spent| spent.rows_affected())
}

/// The reset tokens over PostgreSQL, as the currency check of the mail relay.
#[derive(Debug, Clone)]
pub struct PgPasswordResetTokens {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

impl PgPasswordResetTokens {
    /// The check over `pool`; `clock` says what has expired.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self { pool, clock }
    }

    /// Whether a token with the digest exists, has not been used, has not expired and belongs to
    /// an account that still exists.
    async fn current(&self, token_hash: &str) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM password_reset_tokens AS token \
             JOIN users ON users.id = \
                 (CASE WHEN token.user_id ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
                  THEN token.user_id::uuid END) \
             WHERE token.token_hash = $1::bpchar AND token.is_used = FALSE AND token.expires_at >= $2)",
        )
        .bind(token_hash)
        .bind(OffsetDateTime::from(self.clock.now()))
        .fetch_one(&self.pool)
        .await
    }
}

#[async_trait]
impl CurrencyCheck for PgPasswordResetTokens {
    async fn is_current(&self, token: &TokenReference) -> Result<bool, CurrencyError> {
        self.current(&token.hash).await.map_err(|error| {
            tracing::warn!(%error, "the password-reset tokens could not be read");
            CurrencyError::Store
        })
    }
}

/// Stores the requests for a password reset over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgPasswordResetStore {
    pool: PgPool,
    mail: MailOutbox,
    clock: Arc<dyn Clock>,
}

impl PgPasswordResetStore {
    /// The store over `pool`; `mail` writes the intents.
    #[must_use]
    pub const fn new(pool: PgPool, mail: MailOutbox, clock: Arc<dyn Clock>) -> Self {
        Self { pool, mail, clock }
    }

    async fn store(&self, issue: &PasswordResetIssue) -> Result<(), BoxError> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        // The row of the account is locked until the commit: a change of the address or of the
        // password that commits first shows here, and one that follows invalidates this token.
        let owner: Option<String> =
            sqlx::query_scalar("SELECT email FROM users WHERE id = $1::uuid FOR UPDATE")
                .bind(issue.token.user_id.to_string())
                .fetch_optional(work.connection())
                .await?;
        if owner.as_deref() != Some(issue.email.as_str()) {
            return Err("the account is gone or has another address".into());
        }
        insert(work.connection(), &issue.token).await?;
        outbox::append(work.connection(), &issue.outbox).await?;
        self.mail
            .append(
                work.connection(),
                &issue.mails,
                &issue.token.user_id.to_string(),
                self.clock.now(),
            )
            .await?;
        work.commit().await?;
        Ok(())
    }
}

#[async_trait]
impl PasswordResetStore for PgPasswordResetStore {
    async fn issue(&self, issue: &PasswordResetIssue) -> Result<(), PasswordResetStoreError> {
        self.store(issue).await.map_err(|error| {
            tracing::warn!(%error, "a password-reset request could not be stored");
            PasswordResetStoreError
        })
    }
}

/// Removes the reset tokens of a deleted account, in the transaction of the deletion.
#[derive(Debug, Clone, Copy, Default)]
pub struct PasswordResetTokensCleanup;

#[async_trait]
impl UserDeletionCleanup for PasswordResetTokensCleanup {
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let transaction = PgDeletionTransaction::of(transaction)
            .ok_or("the deletion does not run on PostgreSQL")?;
        sqlx::query("DELETE FROM password_reset_tokens WHERE user_id = $1")
            .bind(user.id().to_string())
            .execute(transaction.connection())
            .await?;
        Ok(())
    }
}
