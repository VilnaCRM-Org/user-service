//! The `users` table.
//!
//! A write is one upsert statement. Two registrations of one address in different case collide on
//! the partial unique index over `normalized_email`, and the loser gets
//! [`UserRepositoryError::DuplicateEmail`], recognised by the name of the index and never by the
//! text of the message.

use async_trait::async_trait;
use shared_domain::Uuid;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use user_domain::user::{
    AvatarKey, SavedUser, User, UserRecord, UserRepository, UserRepositoryError, normalize_email,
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
    last_accepted_totp_timestep = EXCLUDED.last_accepted_totp_timestep, \
    has_password = EXCLUDED.has_password, pending_email = EXCLUDED.pending_email, \
    avatar_key = EXCLUDED.avatar_key \
    RETURNING (SELECT email FROM previous) AS previous_email";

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
        let record = user.record();
        sqlx::query(UPSERT)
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
        sqlx::query(concat!(
            "SELECT ",
            user_columns!(),
            " FROM users WHERE normalized_email = ANY($1) ORDER BY normalized_email"
        ))
        .bind(&normalized)
        .fetch_all(&self.pool)
        .await
        .and_then(|rows| rows.iter().map(user_of).collect())
        .map_err(|error| read_failed(&error))
    }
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
impl UserRepository for PgUserRepository {
    async fn save(&self, user: &User) -> Result<SavedUser, UserRepositoryError> {
        self.insert_or_replace(user).await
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
