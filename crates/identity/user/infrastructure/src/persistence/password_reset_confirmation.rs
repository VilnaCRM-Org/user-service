//! The confirmation of a password reset in one transaction.
//!
//! The token is consumed first with one conditional update, so of several parallel confirmations
//! exactly one gets the user and the others read the row again to say why they lost. The password
//! of the user is then replaced with an update by identifier, which never re-creates an account
//! that was deleted in between. The other reset tokens of the user, a pending e-mail change and the
//! pending second steps of a sign-in are ended in the same transaction. The registered hooks run
//! on the same connection, every session and refresh token of the user is revoked, and the outbox
//! rows and the mail intents are written before the commit. The cache keys of the user are forgotten after the commit.

use std::any::Any;
use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::BoxError;
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::mail::{AppendError, MailOutbox};
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::{PgConnection, PgPool};
use user_domain::password_reset::confirmation::REVOCATION_REASON;
use user_domain::password_reset::{
    ConfirmationError, CredentialResetHook, PasswordResetConfirmation, PasswordResetConfirmer,
    PasswordResetToken, ResetTransaction, TokenRefusal, check,
};

use super::email_change_requests::withdraw_on;
use super::password_reset_tokens::{consume, find, invalidate_for_user};
use super::sessions::revoke_on;
use crate::cache::CachedUserRepository;

/// The transaction of a confirmation, as the hooks written for PostgreSQL see it.
///
/// A hook gets it from [`ResetTransaction::as_any_mut`] with [`PgResetTransaction::of`], and runs
/// its statements on [`PgResetTransaction::connection`].
#[derive(Debug)]
pub struct PgResetTransaction {
    work: UnitOfWork,
}

impl PgResetTransaction {
    /// The PostgreSQL transaction behind `transaction`, or `None` for the transaction of another
    /// adapter.
    pub fn of(transaction: &mut dyn ResetTransaction) -> Option<&mut Self> {
        transaction.as_any_mut().downcast_mut::<Self>()
    }

    /// The connection of the transaction.
    pub fn connection(&mut self) -> &mut PgConnection {
        self.work.connection()
    }
}

impl ResetTransaction for PgResetTransaction {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Confirms password resets over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgPasswordResetConfirmer {
    pool: PgPool,
    mail: MailOutbox,
    cache: CachedUserRepository,
}

/// Why the rows of a confirmation were not written.
enum Failure {
    Refused(TokenRefusal),
    UserGone,
    Hook(BoxError),
    Database(sqlx::Error),
    Mail,
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

impl From<AppendError> for Failure {
    fn from(error: AppendError) -> Self {
        tracing::warn!(%error, "the notice mail of a password reset could not be stored");
        Self::Mail
    }
}

impl From<Failure> for ConfirmationError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused(refusal) => Self::Refused(refusal),
            Failure::UserGone => Self::UserGone,
            Failure::Hook(error) => Self::Hook(error),
            Failure::Database(error) => unavailable(&error),
            Failure::Mail => Self::Unavailable,
        }
    }
}

fn unavailable(error: &sqlx::Error) -> ConfirmationError {
    tracing::warn!(%error, "a password reset could not be confirmed");
    ConfirmationError::Unavailable
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the function is the argument of `map_err`, which hands the error over by value"
)]
fn unavailable_sql(error: sqlx::Error) -> ConfirmationError {
    unavailable(&error)
}

impl PgPasswordResetConfirmer {
    /// The confirmer over `pool`; `mail` writes the intents and `cache` forgets the keys of the
    /// user.
    #[must_use]
    pub const fn new(pool: PgPool, mail: MailOutbox, cache: CachedUserRepository) -> Self {
        Self { pool, mail, cache }
    }

    async fn run(
        &self,
        confirmation: &PasswordResetConfirmation,
        hooks: &[Arc<dyn CredentialResetHook>],
    ) -> Result<u64, ConfirmationError> {
        let work = UnitOfWork::begin(&self.pool)
            .await
            .map_err(unavailable_sql)?;
        let mut transaction = PgResetTransaction { work };
        let revoked = self.apply(&mut transaction, confirmation, hooks).await?;
        let PgResetTransaction { work } = transaction;
        work.commit().await.map_err(unavailable_sql)?;
        self.cache.forget(&confirmation.user, None).await;
        Ok(revoked)
    }

    async fn apply(
        &self,
        transaction: &mut PgResetTransaction,
        confirmation: &PasswordResetConfirmation,
        hooks: &[Arc<dyn CredentialResetHook>],
    ) -> Result<u64, Failure> {
        Self::take_token(transaction.connection(), confirmation).await?;
        Self::replace_password(transaction.connection(), confirmation).await?;
        Self::end_stale_state(
            transaction.connection(),
            &confirmation.user.id().to_string(),
        )
        .await?;
        for hook in hooks {
            hook.reset(transaction, &confirmation.user)
                .await
                .map_err(Failure::Hook)?;
        }
        let revoked = revoke_on(
            transaction.connection(),
            &confirmation.user.id().to_string(),
            None,
            confirmation.now,
            REVOCATION_REASON,
        )
        .await?;
        let revocation = (confirmation.revocation)(revoked.sessions).map_err(Failure::Hook)?;
        self.write(transaction.connection(), &revocation, confirmation)
            .await?;
        Ok(revoked.sessions)
    }

    /// Locks the row of the user first, as every writer of the credentials does (lock order: user,
    /// sessions, tokens), before the token: a confirmation and a change of the password of the same
    /// user cannot wait for each other. A user that is gone is reported by the next steps.
    async fn lock_user(
        connection: &mut PgConnection,
        confirmation: &PasswordResetConfirmation,
    ) -> Result<(), Failure> {
        sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE")
            .bind(confirmation.user.id().as_uuid())
            .fetch_optional(connection)
            .await?;
        Ok(())
    }

    /// Consumes the token. A token that cannot be consumed is read again to tell why; one that
    /// reads as usable lost a race to a parallel confirmation, so it counts as used.
    async fn take_token(
        connection: &mut PgConnection,
        confirmation: &PasswordResetConfirmation,
    ) -> Result<(), Failure> {
        Self::lock_user(connection, confirmation).await?;
        let taken = consume(connection, &confirmation.token_hash, confirmation.now).await?;
        if taken.is_some() {
            return Ok(());
        }
        let found = find(connection, &confirmation.token_hash).await?;
        Err(Failure::Refused(refusal(found, confirmation)))
    }

    async fn replace_password(
        connection: &mut PgConnection,
        confirmation: &PasswordResetConfirmation,
    ) -> Result<(), Failure> {
        let changed = sqlx::query(
            "UPDATE users SET password = $2, has_password = TRUE, pending_email = NULL \
                 WHERE id = $1",
        )
        .bind(confirmation.user.id().as_uuid())
        .bind(confirmation.user.password_hash())
        .execute(connection)
        .await?
        .rows_affected();
        if changed == 0 {
            return Err(Failure::UserGone);
        }
        Ok(())
    }

    /// Ends what the old password left behind: the other reset tokens of the user, the pending
    /// e-mail change and the pending second steps of a sign-in started with the old password.
    async fn end_stale_state(connection: &mut PgConnection, user_id: &str) -> Result<(), Failure> {
        invalidate_for_user(connection, user_id).await?;
        withdraw_on(connection, user_id).await?;
        sqlx::query("DELETE FROM pending_two_factor WHERE user_id = $1")
            .bind(user_id)
            .execute(connection)
            .await?;
        Ok(())
    }

    /// Writes the revocation message, then the other messages, then the mail intents.
    async fn write(
        &self,
        connection: &mut PgConnection,
        revocation: &OutboxMessage,
        confirmation: &PasswordResetConfirmation,
    ) -> Result<(), Failure> {
        let mut messages = vec![revocation.clone()];
        messages.extend(confirmation.outbox.iter().cloned());
        outbox::append(connection, &messages).await?;
        self.mail
            .append(
                connection,
                &confirmation.mails,
                &confirmation.user.id().to_string(),
                confirmation.now,
            )
            .await?;
        Ok(())
    }
}

/// Why a token that could not be consumed was refused.
fn refusal(
    found: Option<PasswordResetToken>,
    confirmation: &PasswordResetConfirmation,
) -> TokenRefusal {
    check(found, confirmation.now)
        .err()
        .unwrap_or(TokenRefusal::AlreadyUsed)
}

#[async_trait]
impl PasswordResetConfirmer for PgPasswordResetConfirmer {
    async fn find(
        &self,
        token_hash: &str,
    ) -> Result<Option<PasswordResetToken>, ConfirmationError> {
        let mut connection = self.pool.acquire().await.map_err(unavailable_sql)?;
        find(&mut connection, token_hash)
            .await
            .map_err(unavailable_sql)
    }

    async fn confirm(
        &self,
        confirmation: &PasswordResetConfirmation,
        hooks: &[Arc<dyn CredentialResetHook>],
    ) -> Result<u64, ConfirmationError> {
        self.run(confirmation, hooks).await
    }
}
