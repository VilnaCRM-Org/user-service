//! The `email_change_requests` table, the settlement of a presented token, the currency check of
//! the two mails and the cleanup of a deleted account.
//!
//! An update that names another address writes the request in its own transaction: the counter
//! `users.email_change_seq` of the account is bumped under the lock of its row, the request with
//! the new value replaces the stored one (a lower value never does), and the mails that carry the
//! tokens are queued with it. A presented token is settled in one transaction as well: the account
//! is locked first, then the row of the request is taken by its digest with one
//! `DELETE .. RETURNING`, so of several parallel confirmations exactly one finds it, and the
//! outcome, the revocation of the sessions and the events commit together. A request that is
//! superseded, ran out or whose address is taken is spent all the same.

use std::sync::Arc;
use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::port::mail::{CurrencyCheck, CurrencyError, TokenKind, TokenReference};
use shared_domain::{BoxError, Clock, Uuid};
use shared_infrastructure::mail::MailOutbox;
use shared_infrastructure::persistence::{UnitOfWork, outbox};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::deletion::{DeletionTransaction, UserDeletionCleanup};
use user_domain::email_change::{
    AccountView, Applied, Claim, EmailChangeError, EmailChangeRequest, EmailChangeStore,
    EmailChangeWrite, RequestKind, SettleWrites, Settlement, Verdict, Writes,
};
use user_domain::session::{RevocationReason, RevokedCount};
use user_domain::user::{User, UserRepositoryError, normalize_email};

use super::account_removal::PgDeletionTransaction;
use super::credentials_revocation::CredentialsRevocation;
use super::password_reset_tokens::invalidate_for_user;
use super::sessions::revoke_on;
use super::users::{self, PgUserRepository};
use crate::cache::CachedUserRepository;

const FIND_BY_USER: &str = "SELECT confirmation_token_hash, cancellation_token_hash, user_id, \
     old_email, new_email, expires_at, created_at, request_seq \
     FROM email_change_requests WHERE user_id = $1";

/// The statement that takes the request of a token for good, by the digest of the token.
const fn take_statement(kind: RequestKind) -> &'static str {
    match kind {
        RequestKind::Confirm => {
            "DELETE FROM email_change_requests WHERE confirmation_token_hash = $1::bpchar \
             RETURNING confirmation_token_hash, cancellation_token_hash, user_id, old_email, \
             new_email, expires_at, created_at, request_seq"
        }
        RequestKind::Cancel => {
            "DELETE FROM email_change_requests WHERE cancellation_token_hash = $1::bpchar \
             RETURNING confirmation_token_hash, cancellation_token_hash, user_id, old_email, \
             new_email, expires_at, created_at, request_seq"
        }
    }
}

/// The statement that reads the owner of a token without using it up.
const fn owner_statement(kind: RequestKind) -> &'static str {
    match kind {
        RequestKind::Confirm => {
            "SELECT user_id FROM email_change_requests WHERE confirmation_token_hash = $1::bpchar"
        }
        RequestKind::Cancel => {
            "SELECT user_id FROM email_change_requests WHERE cancellation_token_hash = $1::bpchar"
        }
    }
}

/// Withdraws the request of the user `user_id` on `connection`.
///
/// # Errors
///
/// The error of the database.
pub async fn withdraw_on(connection: &mut PgConnection, user_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM email_change_requests WHERE user_id = $1")
        .bind(user_id)
        .execute(connection)
        .await
        .map(|_deleted| ())
}

/// Stores `request` on `connection` as the request of its account, unless the stored one has a
/// higher sequence. Answers whether it was stored.
///
/// # Errors
///
/// The error of the database.
pub async fn replace_on(
    connection: &mut PgConnection,
    request: &EmailChangeRequest,
) -> Result<bool, sqlx::Error> {
    sqlx::query(
        "INSERT INTO email_change_requests (confirmation_token_hash, cancellation_token_hash, \
         user_id, old_email, new_email, expires_at, created_at, request_seq) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (user_id) DO UPDATE SET \
         confirmation_token_hash = EXCLUDED.confirmation_token_hash, \
         cancellation_token_hash = EXCLUDED.cancellation_token_hash, \
         old_email = EXCLUDED.old_email, new_email = EXCLUDED.new_email, \
         expires_at = EXCLUDED.expires_at, created_at = EXCLUDED.created_at, \
         request_seq = EXCLUDED.request_seq \
         WHERE email_change_requests.request_seq < EXCLUDED.request_seq",
    )
    .bind(&request.confirmation_token_hash)
    .bind(&request.cancellation_token_hash)
    .bind(request.user_id.to_string())
    .bind(&request.old_email)
    .bind(&request.new_email)
    .bind(OffsetDateTime::from(request.expires_at))
    .bind(OffsetDateTime::from(request.created_at))
    .bind(request.sequence)
    .execute(connection)
    .await
    .map(|written| written.rows_affected() == 1)
}

/// The request of the user `user_id`.
///
/// # Errors
///
/// The error of the database, or a decode error for a row whose user is not an identifier.
pub async fn find_by_user(
    connection: &mut PgConnection,
    user_id: &str,
) -> Result<Option<EmailChangeRequest>, sqlx::Error> {
    sqlx::query(FIND_BY_USER)
        .bind(user_id)
        .fetch_optional(connection)
        .await?
        .map(|row| request_of(&row))
        .transpose()
}

const CONFIRM_CURRENT: &str = "SELECT EXISTS (SELECT 1 FROM email_change_requests AS request \
     JOIN users ON users.id = \
         (CASE WHEN request.user_id ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
          THEN request.user_id::uuid END) \
     WHERE request.confirmation_token_hash = $1::bpchar AND request.expires_at >= $2)";

const CANCEL_CURRENT: &str = "SELECT EXISTS (SELECT 1 FROM email_change_requests AS request \
     JOIN users ON users.id = \
         (CASE WHEN request.user_id ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
          THEN request.user_id::uuid END) \
     WHERE request.cancellation_token_hash = $1::bpchar)";

fn request_of(row: &PgRow) -> Result<EmailChangeRequest, sqlx::Error> {
    let user_id: String = row.try_get("user_id")?;
    let expires_at: OffsetDateTime = row.try_get("expires_at")?;
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    Ok(EmailChangeRequest {
        confirmation_token_hash: row.try_get("confirmation_token_hash")?,
        cancellation_token_hash: row.try_get("cancellation_token_hash")?,
        user_id: Uuid::parse(&user_id).map_err(super::decode)?,
        old_email: row.try_get("old_email")?,
        new_email: row.try_get("new_email")?,
        expires_at: expires_at.into(),
        created_at: created_at.into(),
        sequence: row.try_get("request_seq")?,
    })
}

/// Writes what an update does to the request of `user` on `connection`.
///
/// A withdrawal removes the request, a replacement numbers the request with the bumped counter of
/// the account, stores it and queues its mails when it was stored.
///
/// # Errors
///
/// The error of the database or of the mail outbox.
pub async fn write_on(
    connection: &mut PgConnection,
    user: &User,
    write: &EmailChangeWrite<'_>,
    mail: &MailOutbox,
    now: SystemTime,
) -> Result<(), BoxError> {
    match write {
        EmailChangeWrite::Keep => {}
        EmailChangeWrite::Withdraw => {
            withdraw_on(connection, &user.id().to_string()).await?;
        }
        EmailChangeWrite::Replace(issue) => {
            let sequence = users::bump_email_change_sequence_on(connection, user.id()).await?;
            let request = EmailChangeRequest {
                sequence,
                ..issue.request.clone()
            };
            if replace_on(connection, &request).await? {
                mail.append(connection, &issue.mails, &user.id().to_string(), now)
                    .await?;
            }
        }
    }
    Ok(())
}

/// The e-mail change requests over PostgreSQL: the settlement of the tokens.
#[derive(Debug, Clone)]
pub struct PgEmailChangeRequests {
    pool: PgPool,
    mail: MailOutbox,
    cache: CachedUserRepository,
    credentials: CredentialsRevocation,
}

impl PgEmailChangeRequests {
    /// The store over `pool`; `mail` queues the notice of a confirmation and `cache` forgets the
    /// keys of a changed account.
    #[must_use]
    pub const fn new(pool: PgPool, mail: MailOutbox, cache: CachedUserRepository) -> Self {
        Self {
            pool,
            mail,
            cache,
            credentials: CredentialsRevocation::none(),
        }
    }

    /// The store that also revokes the credentials of other contexts, which they key by the old
    /// address, when a confirmation replaces it.
    #[must_use]
    pub fn with_credentials_revocation(mut self, credentials: CredentialsRevocation) -> Self {
        self.credentials = credentials;
        self
    }

    async fn find_owner(
        &self,
        kind: RequestKind,
        token_hash: &str,
    ) -> Result<Option<Uuid>, sqlx::Error> {
        owner_of(&self.pool, kind, token_hash).await
    }

    /// Settles the request. Another account may take the address between the check and the write
    /// (the unique index of `users.email` refuses it); the settlement then runs again, and its check
    /// finds the address taken, which drops the pending address.
    async fn run(
        &self,
        claim: &Claim<'_>,
        writes: SettleWrites<'_>,
    ) -> Result<Settlement, EmailChangeError> {
        match self.attempt(claim, writes).await {
            Err(Attempt::Collision) => self
                .attempt(claim, writes)
                .await
                .map_err(Attempt::into_error),
            other => other.map_err(Attempt::into_error),
        }
    }

    async fn attempt(
        &self,
        claim: &Claim<'_>,
        writes: SettleWrites<'_>,
    ) -> Result<Settlement, Attempt> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        let Some(mut locked) = self.lock(work.connection(), claim).await? else {
            return Ok(Settlement::NotFound);
        };
        let settlement = judge(work.connection(), claim, &locked).await?;
        if settlement == Settlement::Superseded {
            work.commit().await?;
            return Ok(settlement);
        }
        let previous_email = locked.user.email().to_owned();
        self.finish(work.connection(), claim, (&mut locked, settlement), writes)
            .await?;
        work.commit().await?;
        self.cache.forget(&locked.user, Some(&previous_email)).await;
        Ok(settlement)
    }

    /// Applies the settlement to the account and stores what the caller makes of it.
    async fn finish(
        &self,
        connection: &mut PgConnection,
        claim: &Claim<'_>,
        (locked, settlement): (&mut Locked, Settlement),
        writes: SettleWrites<'_>,
    ) -> Result<(), Attempt> {
        let previous_email = locked.user.email().to_owned();
        let revoked = match self.apply(connection, claim, locked, settlement).await {
            Ok(revoked) => revoked,
            Err(error) if is_duplicate_address(error.as_ref()) => return Err(Attempt::Collision),
            Err(error) => return Err(unavailable(error.as_ref()).into()),
        };
        if matches!(settlement, Settlement::Confirmed(_) | Settlement::Cancelled) {
            let written = writes(Applied {
                kind: claim.kind,
                user: &mut locked.user,
                previous_email: &previous_email,
                revoked,
            })
            .map_err(EmailChangeError::from)?;
            self.record(connection, claim, &locked.user.id().to_string(), &written)
                .await
                .map_err(|error| unavailable(error.as_ref()))?;
        }
        Ok(())
    }

    /// Finds the owner of the token, locks the account and takes the request for good, in that
    /// order so that it never waits for the account while it holds the request.
    async fn lock(
        &self,
        connection: &mut PgConnection,
        claim: &Claim<'_>,
    ) -> Result<Option<Locked>, sqlx::Error> {
        // On the connection of the transaction: a second connection from the pool would deadlock a
        // pool whose connections all hold a transaction that waits for one.
        let Some(owner) = owner_of(&mut *connection, claim.kind, claim.token_hash).await? else {
            return Ok(None);
        };
        let Some((user, sequence)) = users::lock_on(connection, owner).await? else {
            return Ok(None);
        };
        Ok(take_on(connection, claim.kind, claim.token_hash)
            .await?
            .map(|request| Locked {
                user,
                sequence,
                request,
            }))
    }

    /// Changes the account as the settlement says and saves it: the confirmation replaces the address
    /// and revokes every session, anything else only drops the pending address.
    async fn apply(
        &self,
        connection: &mut PgConnection,
        claim: &Claim<'_>,
        locked: &mut Locked,
        settlement: Settlement,
    ) -> Result<RevokedCount, BoxError> {
        let revoked = if matches!(settlement, Settlement::Confirmed(_)) {
            // The credentials of other contexts are keyed by the address that is going away.
            self.credentials
                .revoke(connection, locked.user.email())
                .await?;
            locked
                .user
                .complete_email_change(&locked.request.new_email, claim.context);
            let revoked = revoke_on(
                connection,
                &locked.user.id().to_string(),
                None,
                claim.now,
                RevocationReason::EmailChange,
            )
            .await?;
            invalidate_for_user(connection, &locked.user.id().to_string()).await?;
            revoked
        } else {
            locked.user.cancel_email_change();
            RevokedCount::default()
        };
        PgUserRepository::new(self.pool.clone())
            .update_on(connection, &locked.user)
            .await?;
        Ok(revoked)
    }

    async fn record(
        &self,
        connection: &mut PgConnection,
        claim: &Claim<'_>,
        user_id: &str,
        written: &Writes,
    ) -> Result<(), BoxError> {
        outbox::append(connection, &written.outbox).await?;
        self.mail
            .append(connection, &written.mails, user_id, claim.now)
            .await?;
        Ok(())
    }
}

/// The locked account with the request that was taken from it.
struct Locked {
    user: User,
    sequence: i64,
    request: EmailChangeRequest,
}

/// What presenting the token comes to, judged on the locked account.
async fn judge(
    connection: &mut PgConnection,
    claim: &Claim<'_>,
    locked: &Locked,
) -> Result<Settlement, sqlx::Error> {
    let taken = claim.kind == RequestKind::Confirm
        && users::address_taken_on(
            connection,
            &normalize_email(&locked.request.new_email),
            locked.user.id(),
        )
        .await?;
    let verdict = locked.request.verdict(
        claim.kind,
        &AccountView {
            pending_email: locked.user.pending_email(),
            sequence: locked.sequence,
            address_taken: taken,
            now: claim.now,
        },
    );
    Ok(match (verdict, claim.kind) {
        (Verdict::Superseded, _) => Settlement::Superseded,
        (Verdict::Expired, _) => Settlement::Expired,
        (Verdict::Taken, _) => Settlement::Taken,
        (Verdict::Apply, RequestKind::Confirm) => Settlement::Confirmed(locked.user.id()),
        (Verdict::Apply, RequestKind::Cancel) => Settlement::Cancelled,
    })
}

/// Takes the request of the token for good.
async fn take_on(
    connection: &mut PgConnection,
    kind: RequestKind,
    token_hash: &str,
) -> Result<Option<EmailChangeRequest>, sqlx::Error> {
    sqlx::query(take_statement(kind))
        .bind(token_hash)
        .fetch_optional(connection)
        .await?
        .map(|row| request_of(&row))
        .transpose()
}

/// The owner of the request that holds the token, read through `executor`.
async fn owner_of<'e, E>(
    executor: E,
    kind: RequestKind,
    token_hash: &str,
) -> Result<Option<Uuid>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query_scalar::<_, String>(owner_statement(kind))
        .bind(token_hash)
        .fetch_optional(executor)
        .await?
        .map(|id| Uuid::parse(&id).map_err(super::decode))
        .transpose()
}

/// How an attempt to settle ended without a settlement.
#[derive(Debug)]
enum Attempt {
    /// The unique index of the address refused the write: another account holds it now.
    Collision,
    /// The store failed.
    Failed(EmailChangeError),
}

impl Attempt {
    /// The error of the caller; a collision that is still there after the retry is a failure.
    const fn into_error(self) -> EmailChangeError {
        match self {
            Self::Collision => EmailChangeError::Unavailable,
            Self::Failed(error) => error,
        }
    }
}

impl From<sqlx::Error> for Attempt {
    fn from(error: sqlx::Error) -> Self {
        Self::Failed(unavailable(&error))
    }
}

impl From<EmailChangeError> for Attempt {
    fn from(error: EmailChangeError) -> Self {
        Self::Failed(error)
    }
}

/// Whether `error` is the refusal of the unique index of the address.
fn is_duplicate_address(error: &(dyn std::error::Error + 'static)) -> bool {
    matches!(
        error.downcast_ref::<UserRepositoryError>(),
        Some(UserRepositoryError::DuplicateEmail { .. })
    )
}

fn unavailable(error: &dyn std::error::Error) -> EmailChangeError {
    tracing::warn!(%error, "an e-mail change could not be settled");
    EmailChangeError::Unavailable
}

#[async_trait]
impl EmailChangeStore for PgEmailChangeRequests {
    async fn owner(
        &self,
        kind: RequestKind,
        token_hash: &str,
    ) -> Result<Option<Uuid>, EmailChangeError> {
        self.find_owner(kind, token_hash)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn settle(
        &self,
        claim: &Claim<'_>,
        writes: SettleWrites<'_>,
    ) -> Result<Settlement, EmailChangeError> {
        self.run(claim, writes).await
    }
}

/// The e-mail change requests over PostgreSQL, as the currency check of the mail relay.
///
/// The mail that carries a token is current while a request holds it and its account exists, and a
/// confirmation mail only until the request runs out.
#[derive(Debug, Clone)]
pub struct PgEmailChangeTokens {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

impl PgEmailChangeTokens {
    /// The check over `pool`; `clock` says what has expired.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self { pool, clock }
    }

    /// Whether a request holds the token, and, for a confirmation, has not run out.
    async fn current(&self, token: &TokenReference) -> Result<bool, sqlx::Error> {
        let query = sqlx::query_scalar::<_, bool>(if token.kind == TokenKind::EmailChangeConfirm {
            CONFIRM_CURRENT
        } else {
            CANCEL_CURRENT
        })
        .bind(&token.hash);
        if token.kind == TokenKind::EmailChangeConfirm {
            query.bind(OffsetDateTime::from(self.clock.now()))
        } else {
            query
        }
        .fetch_one(&self.pool)
        .await
    }
}

#[async_trait]
impl CurrencyCheck for PgEmailChangeTokens {
    async fn is_current(&self, token: &TokenReference) -> Result<bool, CurrencyError> {
        if !matches!(
            token.kind,
            TokenKind::EmailChangeConfirm | TokenKind::EmailChangeCancel
        ) {
            return Err(CurrencyError::Unregistered);
        }
        self.current(token).await.map_err(|error| {
            tracing::warn!(%error, "the e-mail change requests could not be read");
            CurrencyError::Store
        })
    }
}

/// Removes the e-mail change request of a deleted account, in the transaction of the deletion.
#[derive(Debug, Clone, Copy, Default)]
pub struct EmailChangeRequestsCleanup;

#[async_trait]
impl UserDeletionCleanup for EmailChangeRequestsCleanup {
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let transaction = PgDeletionTransaction::of(transaction)
            .ok_or("the deletion does not run on PostgreSQL")?;
        withdraw_on(transaction.connection(), &user.id().to_string()).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Attempt, EmailChangeError, is_duplicate_address};
    use user_domain::user::UserRepositoryError;

    #[test]
    fn a_collision_that_stays_is_a_failure_and_other_errors_pass() {
        assert!(matches!(
            Attempt::Collision.into_error(),
            EmailChangeError::Unavailable
        ));
        assert!(matches!(
            Attempt::from(EmailChangeError::Unavailable).into_error(),
            EmailChangeError::Unavailable
        ));
    }

    #[test]
    fn only_the_refusal_of_the_unique_address_is_a_duplicate_address() {
        let duplicate = UserRepositoryError::DuplicateEmail {
            email: "a@example.com".to_owned(),
        };
        assert!(is_duplicate_address(&duplicate));
        assert!(!is_duplicate_address(&UserRepositoryError::Unavailable));
        assert!(!is_duplicate_address(&std::io::Error::other("down")));
    }
}
