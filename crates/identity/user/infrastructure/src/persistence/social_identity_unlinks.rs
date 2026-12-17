//! The `social_identity_unlinks` table: the record of the links that users removed.
//!
//! The record is written with `ON CONFLICT DO NOTHING` on its unique key, so the first unlink wins
//! and the stored time is the one of the first unlink, however many unlinks race.

use std::time::SystemTime;

use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::social::{
    SocialIdentityError, SocialProvider, SocialUnlinkRepository, UnlinkedSocialIdentity,
};

use super::social_identities::failed;

/// The records of unlinks over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgSocialUnlinks {
    pool: PgPool,
}

impl PgSocialUnlinks {
    /// The repository over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Writes the record on `connection`; a record that exists for the same user and provider account
/// is kept.
pub(super) async fn insert_tombstone(
    connection: &mut PgConnection,
    record: &UnlinkedSocialIdentity,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO social_identity_unlinks (id, provider, provider_id, user_id, unlinked_at) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (user_id, provider, provider_id) DO NOTHING",
    )
    .bind(&record.id)
    .bind(record.provider.as_str())
    .bind(&record.provider_id)
    .bind(&record.user_id)
    .bind(OffsetDateTime::from(record.unlinked_at))
    .execute(connection)
    .await
    .map(|_| ())
}

fn record_of(row: &PgRow) -> Result<UnlinkedSocialIdentity, sqlx::Error> {
    let name: String = row.try_get("provider")?;
    let provider = SocialProvider::parse(&name).ok_or_else(|| sqlx::Error::ColumnDecode {
        index: "provider".to_owned(),
        source: format!("unknown provider {name}").into(),
    })?;
    let unlinked_at: OffsetDateTime = row.try_get("unlinked_at")?;
    Ok(UnlinkedSocialIdentity {
        id: row.try_get("id")?,
        provider,
        provider_id: row.try_get("provider_id")?,
        user_id: row.try_get("user_id")?,
        unlinked_at: SystemTime::from(unlinked_at),
    })
}

#[async_trait]
impl SocialUnlinkRepository for PgSocialUnlinks {
    async fn save(&self, record: &UnlinkedSocialIdentity) -> Result<(), SocialIdentityError> {
        let mut connection = self.pool.acquire().await.map_err(|error| failed(&error))?;
        insert_tombstone(&mut connection, record)
            .await
            .map_err(|error| failed(&error))
    }

    async fn find(
        &self,
        user_id: &str,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<Option<UnlinkedSocialIdentity>, SocialIdentityError> {
        sqlx::query(
            "SELECT id, provider, provider_id, user_id, unlinked_at FROM social_identity_unlinks \
             WHERE user_id = $1 AND provider = $2 AND provider_id = $3",
        )
        .bind(user_id)
        .bind(provider.as_str())
        .bind(provider_id)
        .fetch_optional(&self.pool)
        .await
        .and_then(|row| row.as_ref().map(record_of).transpose())
        .map_err(|error| failed(&error))
    }

    async fn delete(&self, record: &UnlinkedSocialIdentity) -> Result<(), SocialIdentityError> {
        sqlx::query("DELETE FROM social_identity_unlinks WHERE id = $1")
            .bind(&record.id)
            .execute(&self.pool)
            .await
            .map(|_| ())
            .map_err(|error| failed(&error))
    }
}
