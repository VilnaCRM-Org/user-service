//! The store of a passkey sign-up: the account, its credential and its session in one
//! transaction.
//!
//! The PHP service saved the credential, then the account, then the session, and deleted what it
//! had saved when a later step failed; a crash in between left rows behind. Here the credential,
//! the account with its confirmation token, outbox rows and mail intents, the session with its
//! refresh token and the removal of the challenge are one unit of work: all are written or none.

use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::Clock;
use shared_infrastructure::mail::MailOutbox;
use shared_infrastructure::persistence::UnitOfWork;
use shared_infrastructure::persistence::outbox;
use sqlx::{PgConnection, PgPool};
use user_domain::confirmation::Registration;
use user_domain::passkey::{PasskeySignUp, PasskeySignUpStore, PasskeySignUpStoreError};
use user_domain::user::{SavedUser, UserRepositoryError};

use super::signup_mail_quota::{QuotaError, SignupMailQuota};
use super::users::PgUserRepository;
use super::{
    confirmation_tokens, passkey_challenges, passkey_credentials, refresh_tokens, sessions,
};
use crate::cache::CachedUserRepository;

/// Stores passkey sign-ups over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgPasskeySignUpStore {
    pool: PgPool,
    users: PgUserRepository,
    cache: CachedUserRepository,
    mail: MailOutbox,
    clock: Arc<dyn Clock>,
    quota: SignupMailQuota,
}

impl PgPasskeySignUpStore {
    /// The store over `pool`; `cache` forgets the keys of the new account once it is committed
    /// and `mail` writes the intents.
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
            quota: SignupMailQuota::default(),
        }
    }

    /// The same store within the daily `quota` of the sign-up mails; without it there is no limit.
    #[must_use]
    pub const fn with_signup_mail_quota(mut self, quota: SignupMailQuota) -> Self {
        self.quota = quota;
        self
    }

    async fn store(&self, sign_up: &PasskeySignUp) -> Result<(), PasskeySignUpStoreError> {
        let mut work = UnitOfWork::begin(&self.pool).await.map_err(unavailable)?;
        let saved = self.write_account(work.connection(), sign_up).await?;
        self.write_notices(work.connection(), &sign_up.registration)
            .await?;
        write_session(work.connection(), sign_up).await?;
        self.quota
            .take(
                work.connection(),
                sign_up.registration.mails.len(),
                self.clock.now(),
            )
            .await
            .map_err(quota_refused)?;
        work.commit().await.map_err(unavailable)?;
        self.cache
            .forget(&sign_up.registration.user, saved.previous_email.as_deref())
            .await;
        Ok(())
    }

    /// The credential and the user, in the order of the PHP handler.
    async fn write_account(
        &self,
        connection: &mut PgConnection,
        sign_up: &PasskeySignUp,
    ) -> Result<SavedUser, PasskeySignUpStoreError> {
        if !passkey_credentials::insert_on(&mut *connection, &sign_up.credential)
            .await
            .map_err(unavailable)?
        {
            return Err(PasskeySignUpStoreError::DuplicateCredential);
        }
        self.users
            .save_on(connection, &sign_up.registration.user)
            .await
            .map_err(|error| of_user(&error))
    }

    /// The confirmation token, the event and the mail.
    async fn write_notices(
        &self,
        connection: &mut PgConnection,
        registration: &Registration,
    ) -> Result<(), PasskeySignUpStoreError> {
        confirmation_tokens::insert(&mut *connection, &registration.token)
            .await
            .map_err(unavailable)?;
        outbox::append(&mut *connection, &registration.outbox)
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
            .map_err(unavailable)
    }
}

/// The session, its refresh token, and the end of the challenge.
async fn write_session(
    connection: &mut PgConnection,
    sign_up: &PasskeySignUp,
) -> Result<(), PasskeySignUpStoreError> {
    sessions::insert_session_on(&mut *connection, &sign_up.session)
        .await
        .map_err(unavailable)?;
    refresh_tokens::insert(&mut *connection, &sign_up.refresh_token)
        .await
        .map_err(unavailable)?;
    passkey_challenges::remove_on(connection, &sign_up.challenge_id)
        .await
        .map_err(unavailable)?;
    Ok(())
}

fn unavailable(error: impl std::error::Error) -> PasskeySignUpStoreError {
    tracing::warn!(%error, "a passkey sign-up could not be stored");
    PasskeySignUpStoreError::Unavailable
}

fn quota_refused(error: QuotaError) -> PasskeySignUpStoreError {
    match error {
        QuotaError::Reached(reached) => reached.into(),
        QuotaError::Database(error) => unavailable(error),
    }
}

const fn of_user(error: &UserRepositoryError) -> PasskeySignUpStoreError {
    match error {
        UserRepositoryError::DuplicateEmail { .. } => PasskeySignUpStoreError::DuplicateEmail,
        UserRepositoryError::Unavailable => PasskeySignUpStoreError::Unavailable,
    }
}

#[async_trait]
impl PasskeySignUpStore for PgPasskeySignUpStore {
    async fn complete(&self, sign_up: &PasskeySignUp) -> Result<(), PasskeySignUpStoreError> {
        self.store(sign_up).await
    }
}
