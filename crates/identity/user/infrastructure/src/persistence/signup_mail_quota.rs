//! The daily limit of the sign-up mails, counted in the table `signup_mail_days`.
//!
//! The count is taken on the connection of the transaction that orders the mails: a registration
//! that is refused or fails gives its mails back with the rollback, and the limit holds while
//! Valkey is away. The row of the day is locked until the transaction ends, so the callers take
//! the quota as the last statement before the commit.

use std::time::{Duration, SystemTime};

use sqlx::PgConnection;
use time::OffsetDateTime;
use user_domain::confirmation::SignupMailLimitReached;

/// Adds the mails to the day while the sum stays within the limit; no row means it would not.
const TAKE: &str = "INSERT INTO signup_mail_days (day, ordered) \
    SELECT $1::date, $2::int WHERE $2::int <= $3::int \
    ON CONFLICT (day) DO UPDATE SET ordered = signup_mail_days.ordered + EXCLUDED.ordered \
    WHERE signup_mail_days.ordered + EXCLUDED.ordered <= $3::int";

const SECONDS_PER_DAY: u64 = 86_400;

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

/// How many sign-up mails a day may order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SignupMailQuota {
    limit: u32,
}

impl SignupMailQuota {
    /// A quota of `limit` mails a day in UTC; 0 is no limit, and nothing is counted.
    #[must_use]
    pub const fn new(limit: u32) -> Self {
        Self { limit }
    }

    /// Takes `mails` mails from the day of `now`, in the transaction of `connection`.
    pub(super) async fn take(
        self,
        connection: &mut PgConnection,
        mails: usize,
        now: SystemTime,
    ) -> Result<(), QuotaError> {
        if self.limit == 0 || mails == 0 {
            return Ok(());
        }
        let taken = sqlx::query(TAKE)
            .bind(OffsetDateTime::from(now).date())
            .bind(i32::try_from(mails).unwrap_or(i32::MAX))
            .bind(i32::try_from(self.limit).unwrap_or(i32::MAX))
            .execute(connection)
            .await?;
        if taken.rows_affected() == 0 {
            return Err(SignupMailLimitReached {
                retry_after: until_next_day(now),
            }
            .into());
        }
        Ok(())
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
