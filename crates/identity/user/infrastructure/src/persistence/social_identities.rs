//! The `social_identities` table: the provider accounts that users linked.
//!
//! Two unique constraints decide the races of linking: one per provider account and one per user
//! and provider. A violation is mapped to its refusal by the name of the constraint. Removing a
//! link and writing its tombstone is one transaction, and the removal is the guard: of several
//! parallel unlinks of one link exactly one deletes the row, and the others see zero affected rows
//! and roll back.

use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::BoxError;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::deletion::{DeletionTransaction, UserDeletionCleanup};
use user_domain::social::{
    LinkGuard, SocialIdentity, SocialIdentityError, SocialIdentityRepository, SocialProvider,
    UnlinkedSocialIdentity,
};
use user_domain::user::User;

use super::account_removal::PgDeletionTransaction;
use super::sessions::password_is_unchanged;
use super::social_identity_unlinks::insert_tombstone;

/// The unique constraint of one provider account.
pub(super) const PROVIDER_ACCOUNT_CONSTRAINT: &str = "uniq_social_identities_provider_account";

/// The unique constraint of one provider per user.
pub(super) const USER_PROVIDER_CONSTRAINT: &str = "uniq_social_identities_user_provider";

const BY_ACCOUNT: &str = "SELECT id, provider, provider_id, user_id, created_at, last_used_at \
     FROM social_identities WHERE provider = $1 AND provider_id = $2";

const BY_USER_AND_PROVIDER: &str = "SELECT id, provider, provider_id, user_id, created_at, last_used_at \
     FROM social_identities WHERE user_id = $1 AND provider = $2";

const BY_USER: &str = "SELECT id, provider, provider_id, user_id, created_at, last_used_at \
     FROM social_identities WHERE user_id = $1 ORDER BY created_at, id";

/// Keeps a change of the account waiting until the transaction ends.
const SHARE_USER: &str = "SELECT 1 FROM users WHERE id = CASE WHEN $1::varchar ~ \
    '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN $1::varchar::uuid END \
    FOR SHARE";

/// The links of provider accounts over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgSocialIdentities {
    pool: PgPool,
}

impl PgSocialIdentities {
    /// Stores `identity` whatever its account holds by now. The service links with
    /// `link_if_unchanged`: this is for fixtures.
    ///
    /// # Errors
    ///
    /// The errors of `link_if_unchanged`.
    pub async fn insert(&self, identity: &SocialIdentity) -> Result<(), SocialIdentityError> {
        let mut connection = self.pool.acquire().await.map_err(failed_sql)?;
        insert_identity(&mut connection, identity)
            .await
            .map_err(|error| link_failed(&error))
    }

    /// The repository over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn find_one(
        &self,
        statement: &'static str,
        first: &str,
        second: &str,
    ) -> Result<Option<SocialIdentity>, SocialIdentityError> {
        sqlx::query(statement)
            .bind(first)
            .bind(second)
            .fetch_optional(&self.pool)
            .await
            .map_err(failed_sql)?
            .as_ref()
            .map(identity_of)
            .transpose()
    }

    async fn remove_and_record(
        &self,
        identity: &SocialIdentity,
        record: &UnlinkedSocialIdentity,
    ) -> Result<(), SocialIdentityError> {
        let mut transaction = self.pool.begin().await.map_err(failed_sql)?;
        // The row of the user comes first, as in every change of the account: a password reset
        // that removes the same link holds it.
        sqlx::query(SHARE_USER)
            .bind(&identity.user_id)
            .execute(&mut *transaction)
            .await
            .map_err(failed_sql)?;
        insert_tombstone(&mut transaction, record)
            .await
            .map_err(failed_sql)?;
        let removed = sqlx::query("DELETE FROM social_identities WHERE id = $1")
            .bind(&identity.id)
            .execute(&mut *transaction)
            .await
            .map_err(failed_sql)?
            .rows_affected();
        if removed == 0 {
            return Err(SocialIdentityError::NotFound);
        }
        transaction.commit().await.map_err(failed_sql)
    }

    async fn save_guarded(
        &self,
        identity: &SocialIdentity,
        forgotten: Option<&UnlinkedSocialIdentity>,
        guard: LinkGuard<'_>,
    ) -> Result<bool, SocialIdentityError> {
        let mut transaction = self.pool.begin().await.map_err(failed_sql)?;
        let user_id = &identity.user_id;
        if !is_unchanged(&mut transaction, user_id, guard)
            .await
            .map_err(failed_sql)?
        {
            return Ok(false);
        }
        write_link(&mut transaction, identity, forgotten, guard).await?;
        transaction.commit().await.map_err(failed_sql)?;
        Ok(true)
    }
}

/// Inserts the link and deletes the record `forgotten` of an earlier unlink with it. A link by the
/// address alone that knows of no unlink looks for one again.
async fn write_link(
    connection: &mut PgConnection,
    identity: &SocialIdentity,
    forgotten: Option<&UnlinkedSocialIdentity>,
    guard: LinkGuard<'_>,
) -> Result<(), SocialIdentityError> {
    insert_identity(connection, identity)
        .await
        .map_err(|error| link_failed(&error))?;
    if let Some(record) = forgotten {
        return delete_tombstone(connection, record)
            .await
            .map_err(failed_sql);
    }
    if matches!(guard, LinkGuard::Address(_)) {
        assert_not_unlinked(connection, identity).await?;
    }
    Ok(())
}

/// Refuses a link by the address alone when an unlink of the provider account from the user is
/// recorded. It runs after the insert of the link: an unlink of the same provider account that was
/// running has committed by then.
async fn assert_not_unlinked(
    connection: &mut PgConnection,
    identity: &SocialIdentity,
) -> Result<(), SocialIdentityError> {
    let unlinked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM social_identity_unlinks \
         WHERE user_id = $1 AND provider = $2 AND provider_id = $3)",
    )
    .bind(&identity.user_id)
    .bind(identity.provider.as_str())
    .bind(&identity.provider_id)
    .fetch_one(connection)
    .await
    .map_err(failed_sql)?;
    if unlinked {
        Err(SocialIdentityError::Unlinked)
    } else {
        Ok(())
    }
}

/// Locks the row of the user `FOR SHARE` on the connection of a transaction and answers whether
/// it still has what `guard` names. A user that is gone is a change.
async fn is_unchanged(
    connection: &mut PgConnection,
    user_id: &str,
    guard: LinkGuard<'_>,
) -> Result<bool, sqlx::Error> {
    match guard {
        LinkGuard::Password(hash) => password_is_unchanged(connection, user_id, hash).await,
        LinkGuard::Address(address) => {
            let stored: Option<String> =
                sqlx::query_scalar("SELECT email FROM users WHERE id = $1::uuid FOR SHARE")
                    .bind(user_id)
                    .fetch_optional(connection)
                    .await?;
            Ok(stored.as_deref() == Some(address))
        }
    }
}

async fn delete_tombstone(
    connection: &mut PgConnection,
    record: &UnlinkedSocialIdentity,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM social_identity_unlinks WHERE id = $1")
        .bind(&record.id)
        .execute(connection)
        .await
        .map(|_| ())
}

async fn insert_identity(
    connection: &mut PgConnection,
    identity: &SocialIdentity,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO social_identities \
         (id, provider, provider_id, user_id, created_at, last_used_at) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(&identity.id)
    .bind(identity.provider.as_str())
    .bind(&identity.provider_id)
    .bind(&identity.user_id)
    .bind(OffsetDateTime::from(identity.created_at))
    .bind(OffsetDateTime::from(identity.last_used_at))
    .execute(connection)
    .await
    .map(|_| ())
}

fn identity_of(row: &PgRow) -> Result<SocialIdentity, SocialIdentityError> {
    read(row).map_err(failed_sql)
}

fn read(row: &PgRow) -> Result<SocialIdentity, sqlx::Error> {
    let name: String = row.try_get("provider")?;
    let provider = SocialProvider::parse(&name).ok_or_else(|| sqlx::Error::ColumnDecode {
        index: "provider".to_owned(),
        source: format!("unknown provider {name}").into(),
    })?;
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    let last_used_at: OffsetDateTime = row.try_get("last_used_at")?;
    Ok(SocialIdentity {
        id: row.try_get("id")?,
        provider,
        provider_id: row.try_get("provider_id")?,
        user_id: row.try_get("user_id")?,
        created_at: SystemTime::from(created_at),
        last_used_at: SystemTime::from(last_used_at),
    })
}

/// Logs the cause and gives the port's opaque error.
pub(super) fn failed(error: &sqlx::Error) -> SocialIdentityError {
    tracing::error!(%error, "the social identity store failed");
    SocialIdentityError::Unavailable
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the function is the argument of `map_err`, which hands the error over by value"
)]
/// [`failed`] for `map_err`.
pub(super) fn failed_sql(error: sqlx::Error) -> SocialIdentityError {
    failed(&error)
}

/// The refusal of a violated unique constraint, or the opaque error of any other failure.
pub(super) fn link_failed(error: &sqlx::Error) -> SocialIdentityError {
    match error
        .as_database_error()
        .and_then(|database| database.constraint())
    {
        Some(PROVIDER_ACCOUNT_CONSTRAINT) => SocialIdentityError::ProviderAccountAlreadyLinked,
        Some(USER_PROVIDER_CONSTRAINT) => SocialIdentityError::ProviderAlreadyLinked,
        _ => failed(error),
    }
}

#[async_trait]
impl SocialIdentityRepository for PgSocialIdentities {
    async fn link_if_unchanged(
        &self,
        identity: &SocialIdentity,
        forgotten: Option<&UnlinkedSocialIdentity>,
        guard: LinkGuard<'_>,
    ) -> Result<bool, SocialIdentityError> {
        self.save_guarded(identity, forgotten, guard).await
    }

    async fn touch_last_used(&self, id: &str, at: SystemTime) -> Result<bool, SocialIdentityError> {
        sqlx::query("UPDATE social_identities SET last_used_at = $2 WHERE id = $1")
            .bind(id)
            .bind(OffsetDateTime::from(at))
            .execute(&self.pool)
            .await
            .map(|done| done.rows_affected() > 0)
            .map_err(failed_sql)
    }

    async fn find_by_account(
        &self,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<Option<SocialIdentity>, SocialIdentityError> {
        self.find_one(BY_ACCOUNT, provider.as_str(), provider_id)
            .await
    }

    async fn find_by_user_and_provider(
        &self,
        user_id: &str,
        provider: SocialProvider,
    ) -> Result<Option<SocialIdentity>, SocialIdentityError> {
        self.find_one(BY_USER_AND_PROVIDER, user_id, provider.as_str())
            .await
    }

    async fn find_by_user(
        &self,
        user_id: &str,
    ) -> Result<Vec<SocialIdentity>, SocialIdentityError> {
        sqlx::query(BY_USER)
            .bind(user_id)
            .fetch_all(&self.pool)
            .await
            .map_err(failed_sql)?
            .iter()
            .map(identity_of)
            .collect()
    }

    async fn delete(&self, identity: &SocialIdentity) -> Result<(), SocialIdentityError> {
        sqlx::query("DELETE FROM social_identities WHERE id = $1")
            .bind(&identity.id)
            .execute(&self.pool)
            .await
            .map(|_| ())
            .map_err(failed_sql)
    }

    async fn remove_and_record_unlink(
        &self,
        identity: &SocialIdentity,
        record: &UnlinkedSocialIdentity,
    ) -> Result<(), SocialIdentityError> {
        self.remove_and_record(identity, record).await
    }
}

/// Removes every link of the user on `connection` and records each one as an unlink.
///
/// The records are those of the unlink of the user, so that the provider account does not link
/// itself again by its address. `next_id` names the records. Returns the providers whose link
/// went.
///
/// # Errors
///
/// The error of the database.
pub async fn unlink_all<F>(
    connection: &mut PgConnection,
    user_id: &str,
    unlinked_at: SystemTime,
    mut next_id: F,
) -> Result<Vec<SocialProvider>, sqlx::Error>
where
    F: FnMut() -> String + Send,
{
    let removed = sqlx::query(
        "DELETE FROM social_identities WHERE user_id = $1 RETURNING provider, provider_id",
    )
    .bind(user_id)
    .fetch_all(&mut *connection)
    .await?;
    let mut providers = Vec::with_capacity(removed.len());
    for row in &removed {
        let name: String = row.try_get("provider")?;
        let provider = SocialProvider::parse(&name).ok_or_else(|| sqlx::Error::ColumnDecode {
            index: "provider".to_owned(),
            source: format!("unknown provider {name}").into(),
        })?;
        let record = UnlinkedSocialIdentity {
            id: next_id(),
            provider,
            provider_id: row.try_get("provider_id")?,
            user_id: user_id.to_owned(),
            unlinked_at,
        };
        insert_tombstone(&mut *connection, &record).await?;
        providers.push(provider);
    }
    Ok(providers)
}

/// Removes the links and the unlink records of a user in the transaction of the deletion.
#[derive(Debug, Clone, Copy, Default)]
pub struct SocialIdentityCleanup;

#[async_trait]
impl UserDeletionCleanup for SocialIdentityCleanup {
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let postgres =
            PgDeletionTransaction::of(transaction).ok_or("not a PostgreSQL transaction")?;
        let user_id = user.id().to_string();
        for statement in [
            "DELETE FROM social_identities WHERE user_id = $1",
            "DELETE FROM social_identity_unlinks WHERE user_id = $1",
        ] {
            sqlx::query(statement)
                .bind(&user_id)
                .execute(&mut *postgres.connection())
                .await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
