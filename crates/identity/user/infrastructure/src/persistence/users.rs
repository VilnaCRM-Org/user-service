//! The `users` table.
//!
//! A write is one upsert statement. Two registrations of one address in different case collide on
//! the partial unique index over `normalized_email`, and the loser gets
//! [`UserRepositoryError::DuplicateEmail`], recognised by the name of the index and never by the
//! text of the message.

use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::Uuid;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::deletion::UnconfirmedAccounts;
use user_domain::user::{
    AccountPresence, AccountState, AvatarKey, SavedUser, User, UserColumn, UserRecord,
    UserRepository, UserRepositoryError, normalize_email,
};

/// The unique index that no two users may violate.
pub const NORMALIZED_EMAIL_INDEX: &str = "uniq_users_normalized_email";

/// The columns of a user, in the order every `SELECT` of this file lists them.
macro_rules! user_columns {
    () => {
        "id, email, initials, password, confirmed, two_factor_enabled, two_factor_secret, \
         last_accepted_totp_timestep, has_password, pending_email, avatar_key"
    };
}

/// The insert or replacement of a user. The replay watermark of the TOTP codes never moves back
/// while the secret stays the same: a copy of the user that was read before a code was accepted
/// (the read cache, or a step-up earlier in the same request) must not reopen that code. A new or
/// removed secret takes the watermark that is saved with it.
const UPSERT: &str = "WITH previous AS (SELECT email FROM users WHERE id = $1) \
    INSERT INTO users (id, email, normalized_email, initials, password, confirmed, \
    two_factor_enabled, two_factor_secret, last_accepted_totp_timestep, has_password, \
    pending_email, avatar_key) \
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
    ON CONFLICT (id) DO UPDATE SET email = EXCLUDED.email, \
    normalized_email = EXCLUDED.normalized_email, initials = EXCLUDED.initials, \
    password = EXCLUDED.password, confirmed = EXCLUDED.confirmed, \
    two_factor_enabled = EXCLUDED.two_factor_enabled, \
    two_factor_secret = EXCLUDED.two_factor_secret, \
    last_accepted_totp_timestep = CASE \
    WHEN users.two_factor_secret IS NOT DISTINCT FROM EXCLUDED.two_factor_secret \
    THEN GREATEST(users.last_accepted_totp_timestep, EXCLUDED.last_accepted_totp_timestep) \
    ELSE EXCLUDED.last_accepted_totp_timestep END, \
    has_password = EXCLUDED.has_password, pending_email = EXCLUDED.pending_email, \
    avatar_key = EXCLUDED.avatar_key \
    RETURNING (SELECT email FROM previous) AS previous_email";

/// The replacement of the row of an existing user: the same columns and the same watermark rule as
/// [`UPSERT`], but a row that was removed is not stored again.
const UPDATE: &str = "WITH previous AS (SELECT email FROM users WHERE id = $1) \
    UPDATE users SET email = $2, normalized_email = $3, initials = $4, password = $5, \
    confirmed = $6, two_factor_enabled = $7, two_factor_secret = $8, \
    last_accepted_totp_timestep = CASE \
    WHEN users.two_factor_secret IS NOT DISTINCT FROM $8 \
    THEN GREATEST(users.last_accepted_totp_timestep, $9) \
    ELSE $9 END, \
    has_password = $10, pending_email = $11, avatar_key = $12 \
    WHERE id = $1 RETURNING (SELECT email FROM previous) AS previous_email";

/// The state of an account by its address, as last committed.
const ACCOUNT: &str = "SELECT id, email, credentials_epoch FROM users WHERE email = $1";

/// The same read `FOR SHARE`: a change of the credentials and a removal hold the row locked from
/// their first statement until they commit, so the read waits for them and then sees what they
/// left. It is one statement of its own transaction, so the caller holds no other lock while it
/// waits.
const SETTLED_ACCOUNT: &str =
    "SELECT id, email, credentials_epoch FROM users WHERE email = $1 FOR SHARE";

/// The users over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgUserRepository {
    pool: PgPool,
}

impl PgUserRepository {
    /// The repository over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Inserts or replaces the user on `connection`, so that the write can share the transaction of
    /// the outbox rows of its events. The caller forgets the cache keys after the commit.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::DuplicateEmail`] when another user owns the normalised address,
    /// [`UserRepositoryError::Unavailable`] for any other failure.
    pub async fn save_on(
        &self,
        connection: &mut PgConnection,
        user: &User,
    ) -> Result<SavedUser, UserRepositoryError> {
        write_on(connection, user, UPSERT).await
    }

    /// Replaces the row of the existing user on `connection`. A user that was removed is not stored
    /// again: the write fails as an unavailable store.
    ///
    /// # Errors
    ///
    /// [`UserRepositoryError::DuplicateEmail`] when another user owns the normalised address,
    /// [`UserRepositoryError::Unavailable`] for any other failure and for a missing row.
    pub async fn update_on(
        &self,
        connection: &mut PgConnection,
        user: &User,
    ) -> Result<SavedUser, UserRepositoryError> {
        write_on(connection, user, UPDATE).await
    }

    async fn column(&self, user: &User, column: UserColumn<'_>) -> Result<(), UserRepositoryError> {
        let id = user.id().as_uuid();
        let query = match column {
            UserColumn::AvatarKey => sqlx::query("UPDATE users SET avatar_key = $2 WHERE id = $1")
                .bind(id)
                .bind(user.avatar_key().map(AvatarKey::as_str)),
            UserColumn::PasswordHash { replacing } => {
                sqlx::query("UPDATE users SET password = $2 WHERE id = $1 AND password = $3")
                    .bind(id)
                    .bind(user.password_hash())
                    .bind(replacing)
            }
            UserColumn::TwoFactorSecret => sqlx::query(
                "UPDATE users SET two_factor_secret = $2, last_accepted_totp_timestep = $3 \
                 WHERE id = $1 AND two_factor_enabled = FALSE",
            )
            .bind(id)
            .bind(user.two_factor_secret())
            .bind(user.last_accepted_totp_timestep()),
        };
        query
            .execute(&self.pool)
            .await
            .map(|_updated| ())
            .map_err(|error| read_failed(&error))
    }

    async fn insert_or_replace(&self, user: &User) -> Result<SavedUser, UserRepositoryError> {
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| read_failed(&error))?;
        self.save_on(&mut connection, user).await
    }

    async fn remove(&self, user: &User) -> Result<(), UserRepositoryError> {
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user.id().as_uuid())
            .execute(&self.pool)
            .await
            .map(|_deleted| ())
            .map_err(|error| read_failed(&error))
    }

    async fn by_id(&self, id: &str) -> Result<Option<User>, UserRepositoryError> {
        let Ok(id) = Uuid::parse(id) else {
            return Ok(None);
        };
        sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            " FROM users WHERE id = $1"
        ))
        .bind(id.as_uuid())
        .fetch_optional(&self.pool)
        .await
        .and_then(|row| row.as_ref().map(user_of).transpose())
        .map_err(|error| read_failed(&error))
    }

    async fn by_exact_email(&self, email: &str) -> Result<Option<User>, UserRepositoryError> {
        sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            " FROM users WHERE email = $1 ORDER BY id LIMIT 1"
        ))
        .bind(email)
        .fetch_optional(&self.pool)
        .await
        .and_then(|row| row.as_ref().map(user_of).transpose())
        .map_err(|error| read_failed(&error))
    }

    /// The account of the row whose address is exactly `email`, as `statement` reads it.
    async fn account_of(
        &self,
        statement: &'static str,
        email: &str,
    ) -> Result<Option<AccountState>, UserRepositoryError> {
        let rows = sqlx::query(statement)
            .bind(email)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| read_failed(&error))?;
        for row in &rows {
            if row
                .try_get::<String, _>("email")
                .map_err(|error| read_failed(&error))?
                == email
            {
                return Ok(Some(AccountState {
                    id: Uuid::from_uuid(row.try_get("id").map_err(|error| read_failed(&error))?),
                    credentials_epoch: row
                        .try_get("credentials_epoch")
                        .map_err(|error| read_failed(&error))?,
                }));
            }
        }
        Ok(None)
    }

    /// The users whose normalised address is one of `emails` after normalisation. An address that
    /// normalises to nothing finds nobody.
    async fn by_any_case(&self, emails: &[String]) -> Result<Vec<User>, UserRepositoryError> {
        let mut normalized: Vec<String> = emails
            .iter()
            .map(|email| normalize_email(email))
            .filter(|email| !email.is_empty())
            .collect();
        normalized.sort();
        normalized.dedup();
        if normalized.is_empty() {
            return Ok(Vec::new());
        }
        // `normalized_email <> ''` is the predicate of the partial unique index: with it the planner can
        // prove the index usable in a generic plan too (a statement cache), without it a generic plan
        // scans the table (dba-review L2). It changes no result: empty inputs are dropped above.
        sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            " FROM users WHERE normalized_email = ANY($1) AND normalized_email <> '' ORDER BY normalized_email"
        ))
        .bind(&normalized)
        .fetch_all(&self.pool)
        .await
        .and_then(|rows| rows.iter().map(user_of).collect())
        .map_err(|error| read_failed(&error))
    }
}

#[async_trait]
impl UnconfirmedAccounts for PgUserRepository {
    async fn unconfirmed_before(
        &self,
        before: SystemTime,
        limit: u32,
    ) -> Result<Vec<User>, UserRepositoryError> {
        sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            " FROM users WHERE confirmed = FALSE AND created_at < $1 \
             ORDER BY created_at, id LIMIT $2"
        ))
        .bind(OffsetDateTime::from(before))
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await
        .and_then(|rows| rows.iter().map(user_of).collect())
        .map_err(|error| read_failed(&error))
    }
}

/// Runs the write `sql`, which binds the twelve columns of `user`, on `connection`.
async fn write_on(
    connection: &mut PgConnection,
    user: &User,
    sql: &'static str,
) -> Result<SavedUser, UserRepositoryError> {
    let record = user.record();
    sqlx::query(sql)
        .bind(record.id.as_uuid())
        .bind(&record.email)
        .bind(user.normalized_email())
        .bind(&record.initials)
        .bind(&record.password_hash)
        .bind(record.confirmed)
        .bind(record.two_factor_enabled)
        .bind(&record.two_factor_secret)
        .bind(record.last_accepted_totp_timestep)
        .bind(record.has_password)
        .bind(&record.pending_email)
        .bind(record.avatar_key.as_ref().map(AvatarKey::as_str))
        .fetch_one(connection)
        .await
        .and_then(|row| row.try_get("previous_email"))
        .map(|previous_email| SavedUser { previous_email })
        .map_err(|error| write_failed(&error, &record.email))
}

/// Reads the user `id` on `connection` and locks its row until the end of the transaction, with the
/// counter `email_change_seq` of its e-mail changes.
///
/// # Errors
///
/// The error of the database.
pub async fn lock_on(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<Option<(User, i64)>, sqlx::Error> {
    sqlx::query(concat!(
        "SELECT ",
        user_columns!(),
        ", email_change_seq FROM users WHERE id = $1 FOR UPDATE"
    ))
    .bind(id.as_uuid())
    .fetch_optional(connection)
    .await?
    .map(|row| Ok((user_of(&row)?, row.try_get("email_change_seq")?)))
    .transpose()
}

/// Marks the user `id` as confirmed on `connection`.
///
/// No other column changes, so a password, a two-factor setting or initials that another request
/// wrote after the user was read stay as they are. A missing user is `RowNotFound`.
///
/// # Errors
///
/// The error of the database.
pub async fn confirm_on(connection: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        "UPDATE users SET confirmed = TRUE WHERE id = $1 RETURNING confirmed",
    )
    .bind(id.as_uuid())
    .fetch_one(connection)
    .await
    .map(|_confirmed| ())
}

/// Adds one to the counter `email_change_seq` of the user `id` and returns the new value. The
/// statement locks the row, so concurrent requests of one account are numbered in commit order.
///
/// # Errors
///
/// The error of the database; a missing user is `RowNotFound`.
pub async fn bump_email_change_sequence_on(
    connection: &mut PgConnection,
    id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE users SET email_change_seq = email_change_seq + 1 WHERE id = $1 \
         RETURNING email_change_seq",
    )
    .bind(id.as_uuid())
    .fetch_one(connection)
    .await
}

/// Whether a user other than `except` owns the normalised address `normalized_email`.
///
/// # Errors
///
/// The error of the database.
pub async fn address_taken_on(
    connection: &mut PgConnection,
    normalized_email: &str,
    except: Uuid,
) -> Result<bool, sqlx::Error> {
    // The second predicate lets a generic plan use the partial unique index (dba-review L2); an empty
    // address is never owned, so the answer is the same.
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE normalized_email = $1 AND normalized_email <> '' AND id <> $2)",
    )
    .bind(normalized_email)
    .bind(except.as_uuid())
    .fetch_one(connection)
    .await
}

/// Reads a row of `users` into the aggregate.
fn user_of(row: &PgRow) -> Result<User, sqlx::Error> {
    let avatar_key = row
        .try_get::<Option<String>, _>("avatar_key")?
        .map(|key| AvatarKey::parse(&key))
        .transpose()
        .map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
    Ok(User::restore(UserRecord {
        id: Uuid::from_uuid(row.try_get("id")?),
        email: row.try_get("email")?,
        initials: row.try_get("initials")?,
        password_hash: row.try_get("password")?,
        confirmed: row.try_get("confirmed")?,
        two_factor_enabled: row.try_get("two_factor_enabled")?,
        two_factor_secret: row.try_get("two_factor_secret")?,
        last_accepted_totp_timestep: row.try_get("last_accepted_totp_timestep")?,
        has_password: row.try_get("has_password")?,
        pending_email: row.try_get("pending_email")?,
        avatar_key,
    }))
}

/// Whether `error` is the violation of the unique index over the normalised address.
fn is_duplicate_email(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|database| database.constraint())
        == Some(NORMALIZED_EMAIL_INDEX)
}

fn write_failed(error: &sqlx::Error, email: &str) -> UserRepositoryError {
    if is_duplicate_email(error) {
        return UserRepositoryError::DuplicateEmail {
            email: email.to_owned(),
        };
    }
    read_failed(error)
}

fn read_failed(error: &sqlx::Error) -> UserRepositoryError {
    tracing::warn!(%error, "the users table could not be read or written");
    UserRepositoryError::Unavailable
}

#[async_trait]
impl AccountPresence for PgUserRepository {
    async fn account(&self, email: &str) -> Result<Option<AccountState>, UserRepositoryError> {
        self.account_of(ACCOUNT, email).await
    }

    async fn settled_account(
        &self,
        email: &str,
    ) -> Result<Option<AccountState>, UserRepositoryError> {
        self.account_of(SETTLED_ACCOUNT, email).await
    }
}

/// Raises the credentials epoch of the account with the address `email`.
///
/// Every token request that read the account before then sees another one. It runs first in the
/// transaction that revokes the credentials, on a row that the transaction has locked already.
///
/// # Errors
///
/// The error of the database.
pub async fn bump_credentials_epoch(
    connection: &mut PgConnection,
    email: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET credentials_epoch = credentials_epoch + 1 WHERE email = $1")
        .bind(email)
        .execute(connection)
        .await
        .map(|_updated| ())
}

#[async_trait]
impl UserRepository for PgUserRepository {
    async fn save(&self, user: &User) -> Result<SavedUser, UserRepositoryError> {
        self.insert_or_replace(user).await
    }

    async fn update_column(
        &self,
        user: &User,
        column: UserColumn<'_>,
    ) -> Result<(), UserRepositoryError> {
        self.column(user, column).await
    }

    async fn delete(&self, user: &User) -> Result<(), UserRepositoryError> {
        self.remove(user).await
    }

    async fn find_by_id(&self, id: &str) -> Result<Option<User>, UserRepositoryError> {
        self.by_id(id).await
    }

    async fn find_by_email(&self, email: &str) -> Result<Option<User>, UserRepositoryError> {
        self.by_exact_email(email).await
    }

    async fn find_by_email_case_insensitive(
        &self,
        email: &str,
    ) -> Result<Vec<User>, UserRepositoryError> {
        self.by_any_case(&[email.to_owned()]).await
    }

    async fn find_by_emails(&self, emails: &[String]) -> Result<Vec<User>, UserRepositoryError> {
        self.by_any_case(emails).await
    }
}

#[cfg(test)]
mod tests;
