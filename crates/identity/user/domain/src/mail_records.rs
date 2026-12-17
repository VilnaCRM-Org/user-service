//! The port that removes the mail records of a user.
//!
//! A mail record is a durable intent of a mail (the `mail_deliveries` row): its payload holds the
//! address of the user and, until it is sent, a raw token. The record belongs to the event that
//! caused the mail, and that event belongs to the user.

use shared_domain::Uuid;

/// The store of the mail records could not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the mail records could not be removed")]
pub struct MailRecordsError;

/// Removes the mail records of a user.
#[async_trait::async_trait]
pub trait MailRecords: std::fmt::Debug + Send + Sync {
    /// Removes every mail record that an event of `user_id` caused, in any status, and answers how
    /// many were removed. Removing twice removes nothing the second time.
    ///
    /// # Errors
    ///
    /// [`MailRecordsError`] when the store failed; nothing is removed then.
    async fn remove_for_user(&self, user_id: Uuid) -> Result<u64, MailRecordsError>;
}
