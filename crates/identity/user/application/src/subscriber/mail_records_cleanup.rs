//! Removes the mail records of a deleted account.
//!
//! A pending record holds the address of the user and a raw token, sealed, until the relay sends
//! it. When the account is gone, no record that its events caused is kept.

use std::sync::Arc;

use serde_json::Value;
use shared_application::consumer::{ConsumedMessage, HandlerError, MessageHandler};
use shared_domain::Uuid;
use user_domain::mail_records::MailRecords;
use user_domain::user::UserDeleted;

/// The name of the subscriber in the failure metric.
pub const SUBSCRIBER: &str = "mail_records_cleanup";

/// Removes the mail records of `data.userId` of `user.deleted`.
#[derive(Debug, Clone)]
pub struct MailRecordsCleanup {
    records: Arc<dyn MailRecords>,
}

impl MailRecordsCleanup {
    /// The subscriber over `records`.
    #[must_use]
    pub fn new(records: Arc<dyn MailRecords>) -> Self {
        Self { records }
    }

    /// The event type this subscriber is registered for.
    #[must_use]
    pub const fn event_type() -> &'static str {
        UserDeleted::EVENT_TYPE
    }
}

#[async_trait::async_trait]
impl MessageHandler for MailRecordsCleanup {
    async fn handle(&self, message: &ConsumedMessage) -> Result<(), HandlerError> {
        let user_id = message
            .envelope
            .pointer("/data/userId")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse(text).ok())
            .ok_or_else(|| HandlerError::Permanent("the event has no valid user id".to_owned()))?;
        self.records
            .remove_for_user(user_id)
            .await
            .map(|_removed| ())
            .map_err(|_unavailable| {
                HandlerError::Transient("the mail records could not be removed".to_owned())
            })
    }
}

#[cfg(test)]
mod tests;
