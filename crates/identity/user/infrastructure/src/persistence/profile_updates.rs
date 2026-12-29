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
use user_domain::email_change::EmailChangeWrite;
use user_domain::profile::{ProfileChange, ProfileError, ProfileEvents, ProfileStore};
use user_domain::session::{RevocationReason, RevokedCount};

use super::credentials_revocation::CredentialsRevocation;
use super::signup_mail_quota::{QuotaError, SignupMailQuota};
use super::{email_change_requests, password_reset_tokens, sessions};
use crate::cache::CachedUserRepository;

/// The mails of one address change to the present address: that it was requested, and that it was
/// completed.
const NOTICES_PER_CHANGE: i32 = 2;

/// Locks the row of the account first in the transaction and reads the address and the password it
/// holds now.
const LOCK_ACCOUNT: &str = "SELECT email, password FROM users WHERE id = $1 FOR UPDATE";

/// The columns that a profile update owns. `$3` tells whether the password changes: otherwise the
/// password and its flag are left as the row holds them.
const UPDATE_PROFILE_COLUMNS: &str = "UPDATE users SET initials = $2, \
    password = CASE WHEN $3 THEN $4 ELSE password END, \
    has_password = CASE WHEN $3 THEN TRUE ELSE has_password END, pending_email = $5 \
    WHERE id = $1";

/// The profile updates over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgProfileStore {
    pool: PgPool,
    cache: CachedUserRepository,
    mail: MailOutbox,
    clock: Arc<dyn Clock>,
    quota: SignupMailQuota,
    credentials: CredentialsRevocation,
}

impl PgProfileStore {
    /// The store over `pool`; `cache` forgets the keys of the account once a change is committed,
    /// `mail` queues the mails of an e-mail change, `clock` stamps them and `quota` limits them.
    #[must_use]
    pub fn new(
        pool: PgPool,
        cache: CachedUserRepository,
        mail: MailOutbox,
        clock: Arc<dyn Clock>,
        quota: SignupMailQuota,
    ) -> Self {
        Self {
            pool,
            cache,
            mail,
            clock,
            quota,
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
        let previous_email = self.write_on(work.connection(), change, events).await?;
        work.commit().await.map_err(unavailable)?;
        self.cache
            .forget(change.user, Some(previous_email.as_str()))
            .await;
        Ok(())
    }

    /// Writes everything of the update on `connection` and answers the address that the row held.
    async fn write_on(
        &self,
        connection: &mut PgConnection,
        change: &ProfileChange<'_>,
        events: ProfileEvents<'_>,
    ) -> Result<String, ProfileError> {
        let previous_email = Self::store_account(connection, change).await?;
        let revoked = self
            .revoke_others(connection, change, &previous_email)
            .await?;
        self.write_email_change(connection, change).await?;
        outbox::append(connection, &events(revoked)?)
            .await
            .map_err(unavailable)?;
        self.take_quota(connection, &change.email_change).await?;
        Ok(previous_email)
    }

    /// Stores or withdraws the pending e-mail change and queues its mails.
    async fn write_email_change(
        &self,
        connection: &mut PgConnection,
        change: &ProfileChange<'_>,
    ) -> Result<(), ProfileError> {
        email_change_requests::write_on(
            connection,
            change.user,
            &change.email_change,
            &self.mail,
            self.clock.now(),
        )
        .await
        .map_err(|error| unavailable_cause(error.as_ref()))
    }

    /// Takes the mails of an address change from the limits of the day, as the last statement of the
    /// transaction. The mail to the new address, which the caller chose, counts for its recipient
    /// too. The notices to the present address count for the day alone, and the one of the completed
    /// change is taken here in advance, so that it is never refused.
    async fn take_quota(
        &self,
        connection: &mut PgConnection,
        change: &EmailChangeWrite<'_>,
    ) -> Result<(), ProfileError> {
        let EmailChangeWrite::Replace(issue) = change else {
            return Ok(());
        };
        self.quota
            .take_with_notices(
                connection,
                issue
                    .mails
                    .iter()
                    .filter(|mail| mail.recipient == issue.request.new_email),
                NOTICES_PER_CHANGE,
                self.clock.now(),
            )
            .await
            .map_err(|error| match error {
                QuotaError::Reached(reached) => reached.into(),
                QuotaError::Database(error) => unavailable(error),
            })
    }

    /// Locks the row of the account, reads its address as it is now and writes the columns that a
    /// profile update owns: the initials, the pending address and, only when the password changes,
    /// the password. The other columns (a password that a reset wrote, the two-factor settings, the
    /// avatar) stay as the row holds them, whatever the copy that the update read before. An update
    /// that rests on a check is refused once the password or the address differs. Answers
    /// the address that the row held.
    async fn store_account(
        connection: &mut PgConnection,
        change: &ProfileChange<'_>,
    ) -> Result<String, ProfileError> {
        let record = change.user.record();
        let (address, password) = Self::lock_account(connection, record.id.as_uuid()).await?;
        if change
            .checked
            .is_some_and(|read| read.email() != address || read.password_hash() != password)
        {
            return Err(ProfileError::CredentialsChanged);
        }
        sqlx::query(UPDATE_PROFILE_COLUMNS)
            .bind(record.id.as_uuid())
            .bind(&record.initials)
            .bind(change.revoke_others.is_some())
            .bind(&record.password_hash)
            .bind(&record.pending_email)
            .execute(connection)
            .await
            .map_err(unavailable)?;
        Ok(address)
    }

    /// Locks the row of the account and reads its address and password; an account that is gone is
    /// a failure.
    async fn lock_account(
        connection: &mut PgConnection,
        id: uuid::Uuid,
    ) -> Result<(String, String), ProfileError> {
        let locked: Option<(String, String)> = sqlx::query_as(LOCK_ACCOUNT)
            .bind(id)
            .fetch_optional(connection)
            .await
            .map_err(unavailable)?;
        locked.ok_or_else(|| {
            tracing::warn!("a profile update found no account to store");
            ProfileError::Unavailable
        })
    }

    /// Revokes the other sessions and, as the password changed, the pending second steps and the credentials that other
    /// contexts hold by the e-mail of the account: a stolen token must not outlive the password it
    /// was issued under.
    async fn revoke_others(
        &self,
        connection: &mut PgConnection,
        change: &ProfileChange<'_>,
        address: &str,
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
            .revoke(connection, address)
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
