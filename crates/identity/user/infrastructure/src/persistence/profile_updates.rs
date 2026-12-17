//! The unit of work of a profile update.
//!
//! The account is stored, the other sessions and their refresh tokens are revoked when the
//! password changed, and the outbox rows of the events are appended in one transaction. The read
//! cache of the account is forgotten once the transaction is committed.

use async_trait::async_trait;
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::PgPool;
use user_domain::profile::{ProfileChange, ProfileError, ProfileEvents, ProfileStore};
use user_domain::session::{RevocationReason, RevokedCount};
use user_domain::user::UserRepositoryError;

use super::{sessions, users::PgUserRepository};
use crate::cache::CachedUserRepository;

/// The profile updates over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgProfileStore {
    pool: PgPool,
    users: PgUserRepository,
    cache: CachedUserRepository,
}

impl PgProfileStore {
    /// The store over `pool`; `cache` forgets the keys of the account once a change is committed.
    #[must_use]
    pub fn new(pool: PgPool, cache: CachedUserRepository) -> Self {
        Self {
            users: PgUserRepository::new(pool.clone()),
            pool,
            cache,
        }
    }

    async fn write(
        &self,
        change: &ProfileChange<'_>,
        events: ProfileEvents<'_>,
    ) -> Result<(), ProfileError> {
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        let saved = self
            .users
            .save_on(work.connection(), change.user)
            .await
            .map_err(failed)?;
        let revoked = match change.revoke_others {
            Some(others) => sessions::revoke_on(
                work.connection(),
                &change.user.id().to_string(),
                others.keep_session_id,
                others.at,
                RevocationReason::PasswordChange,
            )
            .await
            .map_err(unavailable)?,
            None => RevokedCount::default(),
        };
        outbox::append(work.connection(), &events(revoked)?)
            .await
            .map_err(unavailable)?;
        work.commit().await.map_err(unavailable)?;
        self.cache
            .forget(change.user, saved.previous_email.as_deref())
            .await;
        Ok(())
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
