//! The `passkey_credentials` table, and the two cleanups that empty it for a user.
//!
//! The unique index on `credential_id` decides a race between two registrations of one
//! authenticator, and a sign-in writes the new counter with one conditional `UPDATE` that checks
//! the usage it started from, so the counter never rolls back. A password reset and the deletion
//! of an account remove every credential of the user inside their own transaction.

use std::time::SystemTime;

use async_trait::async_trait;
use shared_domain::BoxError;
use shared_infrastructure::persistence::UnitOfWork;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row as _};
use time::OffsetDateTime;
use user_domain::deletion::{DeletionTransaction, UserDeletionCleanup};
use user_domain::passkey::{
    Backup, GuardedSave, PasskeyCredential, PasskeyCredentialStore, PasskeyRecord,
    PasskeyStoreError, PasskeyUsage,
};
use user_domain::password_reset::{CredentialResetHook, ResetTransaction};
use user_domain::user::User;

use super::sessions::password_is_unchanged;
use super::{PgDeletionTransaction, PgResetTransaction};

/// The columns of a row, as one literal so that the statements stay literals.
macro_rules! columns {
    () => {
        "id, user_id, credential_id, public_key, sign_count, transports, aaguid, \
         attestation_type, backup_eligible, backup_status, uv_initialized, user_handle, label, \
         created_at, last_used_at"
    };
}

/// Stores a new credential on `executor`, which is a pool or the connection of a transaction;
/// answers `false` when the credential id is taken.
pub(super) async fn insert_on<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    credential: &PasskeyCredential,
) -> Result<bool, sqlx::Error> {
    let record = &credential.record;
    sqlx::query(
        "INSERT INTO passkey_credentials (id, user_id, credential_id, public_key, sign_count, \
         transports, aaguid, attestation_type, backup_eligible, backup_status, \
         uv_initialized, user_handle, label, created_at, last_used_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) \
         ON CONFLICT (credential_id) DO NOTHING",
    )
    .bind(&credential.id)
    .bind(&credential.user_id)
    .bind(&record.credential_id)
    .bind(&record.public_key)
    .bind(i64::from(record.sign_count))
    .bind(&record.transports)
    .bind(record.aaguid)
    .bind(&record.attestation_type)
    .bind(record.backup.eligible)
    .bind(record.backup.status)
    .bind(record.uv_initialized)
    .bind(&record.user_handle)
    .bind(&credential.label)
    .bind(OffsetDateTime::from(credential.created_at))
    .bind(credential.last_used_at.map(OffsetDateTime::from))
    .execute(executor)
    .await
    .map(|done| done.rows_affected() > 0)
}

/// The passkey credentials over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgPasskeyCredentials {
    pool: PgPool,
}

impl PgPasskeyCredentials {
    /// The store over `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Stores `credential` whatever the account holds by now; answers `false` when its credential
    /// id is stored already. The service registers with `save_if_password`: this is for fixtures.
    ///
    /// # Errors
    ///
    /// [`PasskeyStoreError`] when the store fails.
    pub async fn save(&self, credential: &PasskeyCredential) -> Result<bool, PasskeyStoreError> {
        self.insert(credential)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn insert(&self, credential: &PasskeyCredential) -> Result<bool, sqlx::Error> {
        insert_on(&self.pool, credential).await
    }

    async fn insert_guarded(
        &self,
        credential: &PasskeyCredential,
        expected_password_hash: &str,
    ) -> Result<GuardedSave, sqlx::Error> {
        let mut work = UnitOfWork::begin(&self.pool).await?;
        let user_id = &credential.user_id;
        if !password_is_unchanged(work.connection(), user_id, expected_password_hash).await? {
            return Ok(GuardedSave::PasswordChanged);
        }
        if !insert_on(work.connection(), credential).await? {
            return Ok(GuardedSave::Taken);
        }
        work.commit().await?;
        Ok(GuardedSave::Stored)
    }

    async fn advance(
        &self,
        credential: &PasskeyCredential,
        expected: PasskeyUsage,
    ) -> Result<bool, sqlx::Error> {
        let record = &credential.record;
        sqlx::query(
            "UPDATE passkey_credentials SET sign_count = $2, backup_eligible = $3, \
             backup_status = $4, last_used_at = $5 \
             WHERE id = $1 AND sign_count = $6 AND backup_eligible = $7 AND backup_status = $8",
        )
        .bind(&credential.id)
        .bind(i64::from(record.sign_count))
        .bind(record.backup.eligible)
        .bind(record.backup.status)
        .bind(credential.last_used_at.map(OffsetDateTime::from))
        .bind(i64::from(expected.sign_count))
        .bind(expected.backup.eligible)
        .bind(expected.backup.status)
        .execute(&self.pool)
        .await
        .map(|done| done.rows_affected() > 0)
    }

    async fn remove(&self, id: &str) -> Result<bool, sqlx::Error> {
        sqlx::query("DELETE FROM passkey_credentials WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await
            .map(|done| done.rows_affected() > 0)
    }

    async fn remove_of_user(&self, user_id: &str) -> Result<u64, sqlx::Error> {
        sqlx::query("DELETE FROM passkey_credentials WHERE user_id = $1")
            .bind(user_id)
            .execute(&self.pool)
            .await
            .map(|done| done.rows_affected())
    }

    async fn find_one(
        &self,
        credential_id: &str,
    ) -> Result<Option<PasskeyCredential>, sqlx::Error> {
        sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM passkey_credentials WHERE credential_id = $1"
        ))
        .bind(credential_id)
        .fetch_optional(&self.pool)
        .await?
        .as_ref()
        .map(credential_of)
        .transpose()
    }

    async fn find_all(&self, user_id: &str) -> Result<Vec<PasskeyCredential>, sqlx::Error> {
        sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM passkey_credentials WHERE user_id = $1 ORDER BY created_at, id"
        ))
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?
        .iter()
        .map(credential_of)
        .collect()
    }

    async fn exists(&self, credential_id: &str) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM passkey_credentials WHERE credential_id = $1)",
        )
        .bind(credential_id)
        .fetch_one(&self.pool)
        .await
    }
}

fn credential_of(row: &PgRow) -> Result<PasskeyCredential, sqlx::Error> {
    let sign_count: i64 = row.try_get("sign_count")?;
    let sign_count = u32::try_from(sign_count).map_err(super::decode)?;
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    let last_used_at: Option<OffsetDateTime> = row.try_get("last_used_at")?;
    Ok(PasskeyCredential {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        record: PasskeyRecord {
            credential_id: row.try_get("credential_id")?,
            public_key: row.try_get("public_key")?,
            sign_count,
            transports: row.try_get("transports")?,
            aaguid: row.try_get("aaguid")?,
            attestation_type: row.try_get("attestation_type")?,
            backup: Backup {
                eligible: row.try_get("backup_eligible")?,
                status: row.try_get("backup_status")?,
            },
            uv_initialized: row.try_get("uv_initialized")?,
            user_handle: row.try_get("user_handle")?,
        },
        label: row.try_get("label")?,
        created_at: created_at.into(),
        last_used_at: last_used_at.map(SystemTime::from),
    })
}

/// Logs the cause and gives the port's opaque error.
fn unavailable(error: &sqlx::Error) -> PasskeyStoreError {
    tracing::error!(%error, "the passkey credential store failed");
    PasskeyStoreError
}

#[async_trait]
impl PasskeyCredentialStore for PgPasskeyCredentials {
    async fn save_if_password(
        &self,
        credential: &PasskeyCredential,
        expected_password_hash: &str,
    ) -> Result<GuardedSave, PasskeyStoreError> {
        self.insert_guarded(credential, expected_password_hash)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn record_usage(
        &self,
        credential: &PasskeyCredential,
        expected: PasskeyUsage,
    ) -> Result<bool, PasskeyStoreError> {
        self.advance(credential, expected)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn delete(&self, id: &str) -> Result<bool, PasskeyStoreError> {
        self.remove(id).await.map_err(|error| unavailable(&error))
    }

    async fn delete_by_user_id(&self, user_id: &str) -> Result<u64, PasskeyStoreError> {
        self.remove_of_user(user_id)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn find_by_credential_id(
        &self,
        credential_id: &str,
    ) -> Result<Option<PasskeyCredential>, PasskeyStoreError> {
        self.find_one(credential_id)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn find_by_user_id(
        &self,
        user_id: &str,
    ) -> Result<Vec<PasskeyCredential>, PasskeyStoreError> {
        self.find_all(user_id)
            .await
            .map_err(|error| unavailable(&error))
    }

    async fn exists_by_credential_id(
        &self,
        credential_id: &str,
    ) -> Result<bool, PasskeyStoreError> {
        self.exists(credential_id)
            .await
            .map_err(|error| unavailable(&error))
    }
}

/// Removes the passkeys of a user whose password was reset, in the transaction of the
/// confirmation: a passkey enrolled by a third party must not survive the reset.
#[derive(Debug, Clone, Copy, Default)]
pub struct PasskeyCredentialsReset;

#[async_trait]
impl CredentialResetHook for PasskeyCredentialsReset {
    async fn reset(
        &self,
        transaction: &mut dyn ResetTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let transaction = PgResetTransaction::of(transaction)
            .ok_or("the password reset does not run on PostgreSQL")?;
        sqlx::query("DELETE FROM passkey_credentials WHERE user_id = $1")
            .bind(user.id().to_string())
            .execute(transaction.connection())
            .await?;
        Ok(())
    }
}

/// Removes the passkeys of a deleted account, in the transaction of the deletion.
#[derive(Debug, Clone, Copy, Default)]
pub struct PasskeyCredentialsCleanup;

#[async_trait]
impl UserDeletionCleanup for PasskeyCredentialsCleanup {
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let transaction = PgDeletionTransaction::of(transaction)
            .ok_or("the deletion does not run on PostgreSQL")?;
        sqlx::query("DELETE FROM passkey_credentials WHERE user_id = $1")
            .bind(user.id().to_string())
            .execute(transaction.connection())
            .await?;
        Ok(())
    }
}
