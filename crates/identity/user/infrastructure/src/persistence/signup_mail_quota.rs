//! The daily limits of the confirmation mails, counted in the tables `signup_mail_recipients` (one
//! address) and `signup_mail_days` (everyone).
//!
//! The counts are taken on the connection of the transaction that orders the mails: a write that is
//! refused or fails gives its mails back with the rollback, and the limits hold while Valkey is
//! away. The row of the day is locked until the transaction ends, so the callers take the quota as
//! the last statement before the commit.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::Sha256;
use shared_domain::port::mail::MailIntent;
use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use user_domain::confirmation::{MailLimitScope, SignupMailLimitReached};
use user_domain::user::normalize_email;

/// Adds the mails to the day while the sum stays within the limit; no row means it would not.
const TAKE_DAY: &str = "INSERT INTO signup_mail_days (day, ordered) \
    SELECT $1::date, $2::int WHERE $2::int <= $3::int \
    ON CONFLICT (day) DO UPDATE SET ordered = signup_mail_days.ordered + EXCLUDED.ordered \
    WHERE signup_mail_days.ordered + EXCLUDED.ordered <= $3::int";

/// Adds the mails to each address while its sum stays within the limit; fewer rows than addresses
/// mean that one does not. The digests are sorted, so two transactions lock the rows in one order.
const TAKE_RECIPIENTS: &str = "INSERT INTO signup_mail_recipients (digest, ordered, expires_at) \
    SELECT digest, mails, $3 FROM unnest($1::bytea[], $2::int[]) AS taken(digest, mails) \
    WHERE mails <= $4::int ORDER BY digest \
    ON CONFLICT (digest) DO UPDATE SET ordered = signup_mail_recipients.ordered + EXCLUDED.ordered \
    WHERE signup_mail_recipients.ordered + EXCLUDED.ordered <= $4::int";

const SECONDS_PER_DAY: u64 = 86_400;

/// Separates the digests of this table from every other use of the key.
const DIGEST_LABEL: &str = "signup-mail-recipient";

/// The quota could not be taken.
#[derive(Debug, thiserror::Error)]
pub(super) enum QuotaError {
    /// The day has fewer mails left than were asked for.
    #[error(transparent)]
    Reached(#[from] SignupMailLimitReached),
    /// The database failed.
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// How many confirmation mails a day in UTC may order; 0 is no limit, and nothing is counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SignupMailLimits {
    /// The mails of all clients together.
    pub everyone: u32,
    /// The mails to one address.
    pub recipient: u32,
}

/// Takes the confirmation mails of a transaction from the limits of the day.
#[derive(Clone)]
pub struct SignupMailQuota {
    limits: SignupMailLimits,
    key: Vec<u8>,
}

impl std::fmt::Debug for SignupMailQuota {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SignupMailQuota")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl SignupMailQuota {
    /// A quota of `limits`; `key` keys the digests of the addresses, so that a copy of the table
    /// does not tell who was sent a mail.
    #[must_use]
    pub fn new(limits: SignupMailLimits, key: &str) -> Self {
        Self {
            limits,
            key: key.as_bytes().to_vec(),
        }
    }

    /// Takes `mails` from the day of `now`, in the transaction of `connection`.
    pub(super) async fn take<'a>(
        &self,
        connection: &mut PgConnection,
        mails: impl Iterator<Item = &'a MailIntent> + Send,
        now: SystemTime,
    ) -> Result<(), QuotaError> {
        self.take_with_notices(connection, mails, 0, now).await
    }

    /// Takes `mails` as [`Self::take`] does, and `notices` more from the day alone: mails to an
    /// address that the caller did not choose, which the limit of a recipient must not count.
    pub(super) async fn take_with_notices<'a>(
        &self,
        connection: &mut PgConnection,
        mails: impl Iterator<Item = &'a MailIntent> + Send,
        notices: i32,
        now: SystemTime,
    ) -> Result<(), QuotaError> {
        let day = OffsetDateTime::from(now).date();
        let mut total = notices;
        let mut recipients: BTreeMap<Vec<u8>, i32> = BTreeMap::new();
        for mail in mails {
            total = total.saturating_add(1);
            let taken = recipients
                .entry(self.digest(day, &mail.recipient))
                .or_default();
            *taken = taken.saturating_add(1);
        }
        if total == 0 {
            return Ok(());
        }
        self.take_recipients(connection, recipients, now).await?;
        self.take_day(connection, day, total, now).await
    }

    async fn take_recipients(
        &self,
        connection: &mut PgConnection,
        recipients: BTreeMap<Vec<u8>, i32>,
        now: SystemTime,
    ) -> Result<(), QuotaError> {
        if self.limits.recipient == 0 {
            return Ok(());
        }
        let wait = until_next_day(now);
        let (digests, mails): (Vec<_>, Vec<_>) = recipients.into_iter().unzip();
        let taken = sqlx::query(TAKE_RECIPIENTS)
            .bind(&digests)
            .bind(&mails)
            .bind(OffsetDateTime::from(now.checked_add(wait).unwrap_or(now)))
            .bind(i32::try_from(self.limits.recipient).unwrap_or(i32::MAX))
            .execute(connection)
            .await?;
        within(
            taken.rows_affected() == u64::try_from(digests.len()).unwrap_or(u64::MAX),
            MailLimitScope::Recipient,
            wait,
        )
    }

    async fn take_day(
        &self,
        connection: &mut PgConnection,
        day: Date,
        mails: i32,
        now: SystemTime,
    ) -> Result<(), QuotaError> {
        if self.limits.everyone == 0 {
            return Ok(());
        }
        let taken = sqlx::query(TAKE_DAY)
            .bind(day)
            .bind(mails)
            .bind(i32::try_from(self.limits.everyone).unwrap_or(i32::MAX))
            .execute(connection)
            .await?;
        within(
            taken.rows_affected() == 1,
            MailLimitScope::Everyone,
            until_next_day(now),
        )
    }

    /// The HMAC-SHA256 of the day and the normalised address.
    fn digest(&self, day: Date, recipient: &str) -> Vec<u8> {
        let message = format!("{DIGEST_LABEL}\n{day}\n{}", normalize_email(recipient));
        Hmac::<Sha256>::new_from_slice(&self.key)
            .into_iter()
            .flat_map(|mut mac| {
                mac.update(message.as_bytes());
                mac.finalize().into_bytes().to_vec()
            })
            .collect()
    }
}

/// The refusal of `scope` unless the mails were `taken`.
fn within(taken: bool, scope: MailLimitScope, retry_after: Duration) -> Result<(), QuotaError> {
    if taken {
        Ok(())
    } else {
        Err(SignupMailLimitReached { scope, retry_after }.into())
    }
}

/// The time from `now` until midnight UTC, more than zero and at most one day.
fn until_next_day(now: SystemTime) -> Duration {
    let since_epoch = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    Duration::from_secs(SECONDS_PER_DAY)
        .saturating_sub(Duration::from_secs(since_epoch.as_secs() % SECONDS_PER_DAY))
}

#[cfg(test)]
mod tests;
