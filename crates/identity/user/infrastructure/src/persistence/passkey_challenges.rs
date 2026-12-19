//! The `passkey_challenges` table.
//!
//! A challenge is claimed by one conditional `UPDATE` of `consumed_at` that also checks the
//! purpose, the expiry (`expires_at > now`: at the expiry the challenge is expired already) and
//! that nobody claimed it: of any number of parallel claims the affected-row count is 1 for
//! exactly one of them, and it returns the row it claimed.

use std::time::SystemTime;

use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::passkey::{
    ChallengeContext, PasskeyChallenge, PasskeyChallengeStore, PasskeyPurpose, PasskeyStoreError,
};

/// The columns of a row, as one literal so that the statements stay literals.
macro_rules! columns {
    () => {
        "id, purpose, challenge, options, state, created_at, expires_at, email, initials, \
         display_name, user_id, remember_me, consumed_at"
    };
}

/// The passkey challenges over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgPasskeyChallenges {
    pool: PgPool,
}

impl PgPasskeyChallenges {
    /// The store over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn insert(&self, challenge: &PasskeyChallenge) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO passkey_challenges (id, purpose, challenge, options, state, created_at, \
             expires_at, email, initials, display_name, user_id, remember_me, consumed_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(&challenge.id)
        .bind(challenge.purpose.as_str())
        .bind(&challenge.challenge)
        .bind(&challenge.options)
        .bind(&challenge.state)
        .bind(OffsetDateTime::from(challenge.created_at))
        .bind(OffsetDateTime::from(challenge.expires_at))
        .bind(&challenge.context.email)
        .bind(&challenge.context.initials)
        .bind(&challenge.context.display_name)
        .bind(&challenge.context.user_id)
        .bind(challenge.context.remember_me)
        .bind(challenge.consumed_at.map(OffsetDateTime::from))
        .execute(&self.pool)
        .await
        .map(|_done| ())
    }

    async fn find(&self, id: &str) -> Result<Option<PasskeyChallenge>, sqlx::Error> {
        sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM passkey_challenges WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .as_ref()
        .map(challenge_of)
        .transpose()
    }

    /// The claim: `user_id` restricts it to a challenge issued for that user.
    async fn claim(
        &self,
        id: &str,
        purpose: PasskeyPurpose,
        user_id: Option<&str>,
        now: SystemTime,
    ) -> Result<Option<PasskeyChallenge>, sqlx::Error> {
        sqlx::query(concat!(
            "UPDATE passkey_challenges SET consumed_at = $4 \
             WHERE id = $1 AND purpose = $2 AND consumed_at IS NULL AND expires_at > $4 \
             AND ($3::varchar IS NULL OR user_id = $3) RETURNING ",
            columns!()
        ))
        .bind(id)
        .bind(purpose.as_str())
        .bind(user_id)
        .bind(OffsetDateTime::from(now))
        .fetch_optional(&self.pool)
        .await?
        .as_ref()
        .map(challenge_of)
        .transpose()
    }

    async fn remove(&self, id: &str) -> Result<bool, sqlx::Error> {
        remove_on(&self.pool, id).await
    }

    async fn purge(&self, now: SystemTime) -> Result<u64, sqlx::Error> {
        sqlx::query("DELETE FROM passkey_challenges WHERE expires_at <= $1")
            .bind(OffsetDateTime::from(now))
            .execute(&self.pool)
            .await
            .map(|done| done.rows_affected())
    }
}

/// Deletes the challenge `id` on `executor`, which is a pool or the connection of a transaction;
/// answers whether there was one.
pub(super) async fn remove_on<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    id: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query("DELETE FROM passkey_challenges WHERE id = $1")
        .bind(id)
        .execute(executor)
        .await
        .map(|done| done.rows_affected() > 0)
}

fn challenge_of(row: &PgRow) -> Result<PasskeyChallenge, sqlx::Error> {
    let purpose: String = row.try_get("purpose")?;
    let purpose = PasskeyPurpose::parse(&purpose).ok_or_else(|| {
        sqlx::Error::Decode(format!("the passkey purpose {purpose:?} is unknown").into())
    })?;
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    let expires_at: OffsetDateTime = row.try_get("expires_at")?;
    let consumed_at: Option<OffsetDateTime> = row.try_get("consumed_at")?;
    Ok(PasskeyChallenge {
        id: row.try_get("id")?,
        purpose,
        challenge: row.try_get("challenge")?,
        options: row.try_get("options")?,
        state: row.try_get("state")?,
        created_at: created_at.into(),
        expires_at: expires_at.into(),
        context: ChallengeContext {
            email: row.try_get("email")?,
            initials: row.try_get("initials")?,
            display_name: row.try_get("display_name")?,
            user_id: row.try_get("user_id")?,
            remember_me: row.try_get("remember_me")?,
        },
        consumed_at: consumed_at.map(SystemTime::from),
    })
}

/// Logs the cause and gives the port's opaque error.
fn unavailable(error: &sqlx::Error) -> PasskeyStoreError {
    tracing::error!(%error, "the passkey challenge store failed");
    PasskeyStoreError
}

#[async_trait::async_trait]
impl PasskeyChallengeStore for PgPasskeyChallenges {
    async fn save(&self, challenge: &PasskeyChallenge) -> Result<(), PasskeyStoreError> {
        self.insert(challenge)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn find_by_id(&self, id: &str) -> Result<Option<PasskeyChallenge>, PasskeyStoreError> {
        self.find(id).await.map_err(|error| unavailable(&error))
    }

    async fn claim_active(
        &self,
        id: &str,
        purpose: PasskeyPurpose,
        now: SystemTime,
    ) -> Result<Option<PasskeyChallenge>, PasskeyStoreError> {
        self.claim(id, purpose, None, now)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn claim_active_for_user(
        &self,
        id: &str,
        purpose: PasskeyPurpose,
        user_id: &str,
        now: SystemTime,
    ) -> Result<Option<PasskeyChallenge>, PasskeyStoreError> {
        self.claim(id, purpose, Some(user_id), now)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn delete(&self, id: &str) -> Result<bool, PasskeyStoreError> {
        self.remove(id).await.map_err(|error| unavailable(&error))
    }

    async fn purge_expired(&self, now: SystemTime) -> Result<u64, PasskeyStoreError> {
        self.purge(now).await.map_err(|error| unavailable(&error))
    }
}
