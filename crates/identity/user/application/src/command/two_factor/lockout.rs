//! The lockout of the second factor of an account, as the checks of codes use it (security finding
//! SEC-32).
//!
//! The count of wrong codes follows the account, not the pending step: the guard counts every wrong
//! code of the account across pending sessions, step-up checks and the disabling of the factor.
//! The failure that reaches the limit locks the second factor for the lock time; while the lock
//! stands every check is refused before the code is looked at. The owner learns of the lock from a
//! notification record, as of the other security events of the account (story 13.2), and a correct
//! code forgets the count.

use serde_json::json;
use shared_application::outbox::{EnvelopeError, notification_message};
use shared_domain::event::EventMetadata;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{Clock, Uuid, UuidGenerator};
use std::sync::Arc;
use user_domain::lockout::LockoutStoreError;
use user_domain::lockout::second_factor::{FailureOutcome, SecondFactorGuard};
use user_domain::notification::NotificationQueue;

use super::error::TwoFactorError;
use crate::subscriber::account_notifications::AccountNotificationSettings;

/// The type of the notification that tells the owner of the lock.
pub const NOTIFICATION_TYPE: &str = "user.account.two_factor_locked";

/// The code in the `data` of the notification.
const NOTIFICATION_CODE: &str = "two_factor_locked";

/// Counts wrong codes of an account, locks its second factor and tells its owner.
#[derive(Debug, Clone)]
pub struct SecondFactorLockout {
    guard: Arc<dyn SecondFactorGuard>,
    queue: Arc<dyn NotificationQueue>,
    settings: AccountNotificationSettings,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn UuidGenerator>,
}

impl SecondFactorLockout {
    /// The lockout over `guard`; the notice of a lock goes to `queue` as `settings` say, with the
    /// time of `clock` and an identifier of `ids`.
    #[must_use]
    pub fn new(
        guard: Arc<dyn SecondFactorGuard>,
        queue: Arc<dyn NotificationQueue>,
        settings: AccountNotificationSettings,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn UuidGenerator>,
    ) -> Self {
        Self {
            guard,
            queue,
            settings,
            clock,
            ids,
        }
    }

    /// Refuses a locked account before its code is looked at.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::TooManyAttempts`] while the lock stands and [`TwoFactorError::Failed`]
    /// when the store cannot answer, which fails closed.
    pub(super) async fn assert_open(&self, user_id: Uuid) -> Result<(), TwoFactorError> {
        if self.guard.is_locked(&user_id.to_string()).await? {
            return Err(self.locked());
        }
        Ok(())
    }

    /// Counts a wrong code and answers the error that it earns: the plain refusal, or the lock when
    /// this code is the one that reaches the limit. The owner is told of a new lock.
    ///
    /// # Errors
    ///
    /// [`TwoFactorError::Failed`] when the store cannot answer.
    pub(super) async fn refused(&self, user_id: Uuid) -> Result<TwoFactorError, TwoFactorError> {
        match self.guard.record_failure(&user_id.to_string()).await? {
            FailureOutcome::Counted => Ok(TwoFactorError::CodeInvalid),
            FailureOutcome::Locked { fresh } => {
                if fresh {
                    self.notify(user_id).await;
                }
                Ok(self.locked())
            }
        }
    }

    /// Forgets the count after a correct code. The code is spent already, so a store that fails is
    /// logged and does not turn the answer into an error.
    pub(super) async fn forgiven(&self, user_id: Uuid) {
        if let Err(error) = self.guard.clear(&user_id.to_string()).await {
            report_unforgiven(&error);
        }
    }

    fn locked(&self) -> TwoFactorError {
        TwoFactorError::TooManyAttempts {
            retry_after: self.guard.policy().window,
        }
    }

    /// Queues the notification of a new lock. A queue that fails is logged: the lock stands.
    async fn notify(&self, user_id: Uuid) {
        if !self.settings.enabled {
            return;
        }
        let Some(record) = self.notice(user_id) else {
            return;
        };
        if self.queue.queue(record).await.is_err() {
            report_unqueued();
        }
    }

    /// The record of the notification of `user_id`, or none when it cannot be built.
    fn notice(&self, user_id: Uuid) -> Option<OutboxMessage> {
        let source = EventMetadata {
            event_id: self.ids.generate(),
            event_type: NOTIFICATION_TYPE,
            occurred_at: self.clock.now(),
        };
        let data = json!({
            "code": NOTIFICATION_CODE,
            "params": { "lockSeconds": self.guard.policy().window.as_secs() },
        });
        notification_message(
            &self.settings.topic,
            &source,
            NOTIFICATION_TYPE,
            user_id,
            &data,
        )
        .map_err(|error| report_unbuilt(&error))
        .ok()
    }
}

fn report_unforgiven(error: &LockoutStoreError) {
    tracing::warn!(%error, "the wrong second-factor codes of an account could not be cleared");
}

fn report_unbuilt(error: &EnvelopeError) {
    tracing::error!(%error, "the notice of a locked second factor cannot be built");
}

fn report_unqueued() {
    tracing::error!("the notice of a locked second factor could not be queued");
}

#[cfg(test)]
mod tests;
