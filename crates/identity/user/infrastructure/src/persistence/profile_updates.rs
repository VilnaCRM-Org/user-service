//! The unit of work of a profile update.
//!
//! The account is stored, the other sessions and their refresh tokens are revoked when the
//! password changed, the request of an e-mail change with the mails of its tokens (or the
//! withdrawal of the pending one), the spending of the outstanding reset tokens when the password
//! changed, and the outbox rows of the events are appended in one
//! transaction. The read cache of the account is forgotten once the transaction is committed.

use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::Clock;
use shared_infrastructure::mail::MailOutbox;
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::{PgConnection, PgPool};
use user_domain::profile::{ProfileChange, ProfileError, ProfileEvents, ProfileStore};
use user_domain::session::{RevocationReason, RevokedCount};
use user_domain::user::UserRepositoryError;

use super::credentials_revocation::CredentialsRevocation;
use super::{email_change_requests, password_reset_tokens, sessions, users::PgUserRepository};
use crate::cache::CachedUserRepository;

/// The profile updates over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgProfileStore {
    pool: PgPool,
    users: PgUserRepository,
    cache: CachedUserRepository,
    mail: MailOutbox,
    clock: Arc<dyn Clock>,
    credentials: CredentialsRevocation,
}

impl PgProfileStore {
    /// The store over `pool`; `cache` forgets the keys of the account once a change is committed,
    /// `mail` queues the mails of an e-mail change and `clock` stamps them.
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
            credentials: CredentialsRevocation::none(),
        }
    }

    /// The store that also revokes the credentials of other contexts when the password changed.
    #[must_use]
    pub fn with_credentials_revocation(mut self, credentials: CredentialsRevocation) -> Self {
        self.credentials = credentials;
        self
    }

    async fn write(
        &self,
        change: &ProfileChange<'_>,
        events: ProfileEvents<'_>,
    ) -> Result<(), ProfileError> {
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        let saved = self
            .users
            .update_on(work.connection(), change.user)
            .await
            .map_err(failed)?;
        let revoked = self.revoke_others(work.connection(), change).await?;
        email_change_requests::write_on(
            work.connection(),
            change.user,
            &change.email_change,
            &self.mail,
            self.clock.now(),
        )
        .await
        .map_err(|error| unavailable_cause(error.as_ref()))?;
        outbox::append(work.connection(), &events(revoked)?)
            .await
            .map_err(unavailable)?;
        work.commit().await.map_err(unavailable)?;
        self.cache
            .forget(change.user, saved.previous_email.as_deref())
            .await;
        Ok(())
    }

    /// Revokes the other sessions and, as the password changed, the pending second steps and the credentials that other
    /// contexts hold by the e-mail of the account: a stolen token must not outlive the password it
    /// was issued under.
    async fn revoke_others(
        &self,
        connection: &mut PgConnection,
        change: &ProfileChange<'_>,
    ) -> Result<RevokedCount, ProfileError> {
        let Some(others) = change.revoke_others else {
            return Ok(RevokedCount::default());
        };
        let user_id = change.user.id().to_string();
        let revoked = sessions::revoke_on(
            connection,
            &user_id,
            others.keep_session_id,
            others.at,
            RevocationReason::PasswordChange,
        )
        .await
        .map_err(unavailable)?;
        // A reset mail issued before the password changed must not open the account afterwards.
        password_reset_tokens::invalidate_for_user(connection, &user_id)
            .await
            .map_err(unavailable)?;
        // A second step started with the old password must not finish after the change.
        sqlx::query("DELETE FROM pending_two_factor WHERE user_id = $1")
            .bind(&user_id)
            .execute(&mut *connection)
            .await
            .map_err(unavailable)?;
        self.credentials
            .revoke(connection, change.user.email())
            .await
            .map_err(|error| unavailable_cause(error.as_ref()))?;
        Ok(revoked)
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the function is the argument of `map_err`, which hands the error over by value"
)]
fn unavailable(error: sqlx::Error) -> ProfileError {
    tracing::warn!(%error, "a profile update could not be stored");
    ProfileError::Unavailable
}

fn unavailable_cause(error: &dyn std::error::Error) -> ProfileError {
    tracing::warn!(%error, "a profile update could not be stored");
    ProfileError::Unavailable
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the function is the argument of `map_err`, which hands the error over by value"
)]
fn failed(error: UserRepositoryError) -> ProfileError {
    tracing::warn!(%error, "a profile update could not be stored");
    ProfileError::Unavailable
}

#[async_trait]
impl ProfileStore for PgProfileStore {
    async fn store(
        &self,
        change: &ProfileChange<'_>,
        events: ProfileEvents<'_>,
    ) -> Result<(), ProfileError> {
        self.write(change, events).await
    }
}
