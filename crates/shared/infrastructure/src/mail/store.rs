//! The `mail_deliveries` table: intents are appended in the transaction of the token they carry
//! and delivered under a lease with a fencing token.
//!
//! A claim raises `fence` and sets the lease; every outcome is an `UPDATE` guarded by the fence it
//! was claimed with and by `status = 'pending'`, so the worker that stalled past its lease finds
//! its write refused (zero rows) once another worker has claimed the row. Rows are taken with
//! `FOR UPDATE SKIP LOCKED`, which holds no lock beyond the statement and is safe behind a pooler.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use shared_domain::Clock;
use shared_domain::port::mail::{
    Claim, DeliveryKey, FailureReason, LeaseTerms, MailDeliveryStore, MailIntent, MailStoreError,
    TokenKind, TokenReference,
};
use shared_domain::value_object::uuid::Uuid;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};
use time::OffsetDateTime;

use super::cipher::PayloadCipher;
use super::payload::{self, associated_data};

/// Writes intents.
#[derive(Debug, Clone)]
pub struct MailOutbox {
    cipher: Arc<PayloadCipher>,
    domain: String,
}

/// An intent could not be appended.
#[derive(Debug, thiserror::Error)]
pub enum AppendError {
    /// The payload could not be encrypted.
    #[error(transparent)]
    Cipher(#[from] super::cipher::CipherError),
    /// The database refused the row.
    #[error("the mail intent could not be written")]
    Database(#[from] sqlx::Error),
}

impl MailOutbox {
    /// An outbox that seals payloads with `cipher` and puts `domain` (the domain of the sender)
    /// in every `Message-ID`.
    #[must_use]
    pub fn new(cipher: Arc<PayloadCipher>, domain: &str) -> Self {
        Self {
            cipher,
            domain: domain.to_owned(),
        }
    }

    /// Appends `intents` on the connection of a unit of work, due at `now`.
    ///
    /// `record_key` is the key of the records that the mails belong to (the id of the user): it is
    /// stored on every row, so that the mail of an account is found and erased by it whatever
    /// the order in which the unit of work wrote the event of the mail, and whether an event was
    /// written at all (a resent confirmation has none).
    ///
    /// The rows exist when the unit of work commits and not at all when it rolls back. An intent
    /// that is already there (same event, type, subscriber and role) is left as it is.
    ///
    /// # Errors
    ///
    /// [`AppendError`] when a payload cannot be sealed or the database refuses a row.
    pub async fn append(
        &self,
        connection: &mut PgConnection,
        intents: &[MailIntent],
        record_key: &str,
        now: SystemTime,
    ) -> Result<(), AppendError> {
        for intent in intents {
            self.insert(connection, intent, record_key, OffsetDateTime::from(now))
                .await?;
        }
        Ok(())
    }

    async fn insert(
        &self,
        connection: &mut PgConnection,
        intent: &MailIntent,
        record_key: &str,
        now: OffsetDateTime,
    ) -> Result<(), AppendError> {
        let sealed = self
            .cipher
            .seal(&payload::encode(intent), &associated_data(&intent.key))?;
        sqlx::query(
            "INSERT INTO mail_deliveries (id, event_id, event_type, subscriber, role, message_id, \
             token_kind, token_hash, payload, next_attempt_at, created_at, updated_at, record_key) \
             VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, $7, $8, $9, $9, $9, $10) \
             ON CONFLICT (event_id, event_type, subscriber, role) DO NOTHING",
        )
        .bind(intent.key.event_id.as_uuid())
        .bind(&intent.key.event_type)
        .bind(&intent.key.subscriber)
        .bind(&intent.key.role)
        .bind(payload::message_id(&intent.key, &self.domain))
        .bind(intent.token.as_ref().map(|token| token.kind.name()))
        .bind(intent.token.as_ref().map(|token| token.hash.as_str()))
        .bind(sealed)
        .bind(now)
        .bind(record_key)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }
}

/// The deliveries over PostgreSQL.
#[derive(Debug, Clone)]
pub struct PgMailDeliveryStore {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    cipher: Arc<PayloadCipher>,
}

impl PgMailDeliveryStore {
    /// The store over `pool`; `clock` stamps leases and outcomes and `cipher` opens payloads.
    #[must_use]
    pub fn new(pool: PgPool, clock: Arc<dyn Clock>, cipher: Arc<PayloadCipher>) -> Self {
        Self {
            pool,
            clock,
            cipher,
        }
    }

    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::from(self.clock.now())
    }

    /// `now` plus `span`; a span too long for the calendar is the end of time.
    fn after(&self, span: Duration) -> OffsetDateTime {
        self.now()
            .checked_add(time::Duration::try_from(span).unwrap_or(time::Duration::MAX))
            .unwrap_or_else(|| OffsetDateTime::from(SystemTime::UNIX_EPOCH))
    }

    /// Fails the rows whose last attempt's lease ran out, then claims the oldest due row.
    async fn take(&self, terms: LeaseTerms) -> Result<Option<Claim>, sqlx::Error> {
        let now = self.now();
        sqlx::query(
            "UPDATE mail_deliveries SET status = 'failed', failure_reason = 'lease_expired', \
             lease_until = NULL, settled_at = $1, updated_at = $1, payload = '' \
             WHERE status = 'pending' AND lease_until <= $1 AND attempts >= $2",
        )
        .bind(now)
        .bind(i32::try_from(terms.max_attempts).unwrap_or(i32::MAX))
        .execute(&self.pool)
        .await?;
        let row = sqlx::query(
            "UPDATE mail_deliveries SET attempts = attempts + 1, fence = fence + 1, \
             lease_until = $2, updated_at = $1 \
             WHERE id = (SELECT id FROM mail_deliveries WHERE status = 'pending' \
             AND next_attempt_at <= $1 AND (lease_until IS NULL OR lease_until <= $1) \
             ORDER BY next_attempt_at, created_at LIMIT 1 FOR UPDATE SKIP LOCKED) \
             RETURNING id, event_id, event_type, subscriber, role, message_id, token_kind, \
             token_hash, payload, attempts, rcpt_failures, fence",
        )
        .bind(now)
        .bind(self.after(terms.lease))
        .fetch_optional(&self.pool)
        .await?;
        row.map(|row| self.claim_of(&row)).transpose()
    }

    fn claim_of(&self, row: &PgRow) -> Result<Claim, sqlx::Error> {
        let key = DeliveryKey {
            event_id: Uuid::from_uuid(row.try_get("event_id")?),
            event_type: row.try_get("event_type")?,
            subscriber: row.try_get("subscriber")?,
            role: row.try_get("role")?,
        };
        let token = token_of(row.try_get("token_kind")?, row.try_get("token_hash")?);
        let opened = self
            .cipher
            .open(
                &row.try_get::<String, _>("payload")?,
                &associated_data(&key),
            )
            .map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
        let intent = payload::decode(&opened, key, token)
            .map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
        Ok(Claim {
            id: Uuid::from_uuid(row.try_get("id")?),
            fence: row.try_get("fence")?,
            attempts: unsigned(row.try_get("attempts")?),
            rcpt_failures: unsigned(row.try_get("rcpt_failures")?),
            message_id: row.try_get("message_id")?,
            intent,
        })
    }

    /// Closes the row of `claim` as `status` (with the reason of a failure), while this worker
    /// still holds it. The sealed payload goes with the delivery: it holds the raw token and the
    /// recipient, and nothing reads a settled row but the counts.
    async fn close(
        &self,
        claim: &Claim,
        status: &str,
        reason: Option<&str>,
    ) -> Result<bool, sqlx::Error> {
        let result = sqlx::query(
            "UPDATE mail_deliveries SET status = $4, failure_reason = $5, lease_until = NULL, \
             settled_at = $3, updated_at = $3, payload = '' \
             WHERE id = $1 AND fence = $2 AND status = 'pending'",
        )
        .bind(claim.id.as_uuid())
        .bind(claim.fence)
        .bind(self.now())
        .bind(status)
        .bind(reason)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn extend(&self, claim: &Claim, lease: Duration) -> Result<bool, sqlx::Error> {
        let result = sqlx::query(
            "UPDATE mail_deliveries SET lease_until = $4, updated_at = $3 \
             WHERE id = $1 AND fence = $2 AND status = 'pending'",
        )
        .bind(claim.id.as_uuid())
        .bind(claim.fence)
        .bind(self.now())
        .bind(self.after(lease))
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn put_back(
        &self,
        claim: &Claim,
        delay: Duration,
        rcpt_stage: bool,
    ) -> Result<bool, sqlx::Error> {
        let result = sqlx::query(
            "UPDATE mail_deliveries SET lease_until = NULL, next_attempt_at = $4, \
             rcpt_failures = rcpt_failures + $5, updated_at = $3 \
             WHERE id = $1 AND fence = $2 AND status = 'pending'",
        )
        .bind(claim.id.as_uuid())
        .bind(claim.fence)
        .bind(self.now())
        .bind(self.after(delay))
        .bind(i32::from(rcpt_stage))
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }
}

fn token_of(kind: Option<String>, hash: Option<String>) -> Option<TokenReference> {
    Some(TokenReference {
        kind: TokenKind::from_name(&kind?)?,
        hash: hash?,
    })
}

fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn store_failed(error: &sqlx::Error) -> MailStoreError {
    tracing::warn!(error = %error, "the mail deliveries could not be read or written");
    MailStoreError
}

#[async_trait]
impl MailDeliveryStore for PgMailDeliveryStore {
    async fn claim(&self, terms: LeaseTerms) -> Result<Option<Claim>, MailStoreError> {
        self.take(terms).await.map_err(|error| store_failed(&error))
    }

    async fn renew(&self, claim: &Claim, lease: Duration) -> Result<bool, MailStoreError> {
        self.extend(claim, lease)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn mark_sent(&self, claim: &Claim) -> Result<bool, MailStoreError> {
        self.close(claim, "sent", None)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn mark_skipped(&self, claim: &Claim) -> Result<bool, MailStoreError> {
        self.close(claim, "skipped", None)
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn mark_failed(
        &self,
        claim: &Claim,
        reason: FailureReason,
    ) -> Result<bool, MailStoreError> {
        self.close(claim, "failed", Some(reason.name()))
            .await
            .map_err(|error| store_failed(&error))
    }

    async fn release(
        &self,
        claim: &Claim,
        delay: Duration,
        rcpt_stage: bool,
    ) -> Result<bool, MailStoreError> {
        self.put_back(claim, delay, rcpt_stage)
            .await
            .map_err(|error| store_failed(&error))
    }
}
