//! Queues the account notification of an event for notification-service.
//!
//! PHP built the `user.account.*` envelope in `AccountNotificationFactory` and queued it from
//! `AccountNotificationEventSubscriber`; here the subscriber of `user.events.v1` builds the same
//! envelope and appends it to the outbox, which the relay publishes to `notifications`. The
//! envelope id is a UUID v5 of the event id and the notification type, so a second delivery of
//! the event appends nothing. `data` holds a code and, for some types, parameters, and never an
//! address, a name or a secret. While the flag `ACCOUNT_NOTIFICATIONS_ENABLED` is false nothing
//! is queued.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{Value, json};
use shared_application::consumer::{ConsumedMessage, HandlerError, MessageHandler};
use shared_application::outbox::notification_message;
use shared_domain::event::EventMetadata;
use shared_domain::value_object::uuid::Uuid;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use user_domain::notification::NotificationQueue;
use user_domain::session::AllSessionsRevoked;
use user_domain::user::{
    EmailChanged, PasswordChanged, TwoFactorDisabled, TwoFactorEnabled, UserUpdated,
};

/// The name of the subscriber in the failure metric.
pub const SUBSCRIBER: &str = "account_notifications";

/// The event types that can produce a notification.
pub const EVENT_TYPES: [&str; 11] = [
    PasswordChanged::EVENT_TYPE,
    "user.password_reset_confirmed",
    EmailChanged::EVENT_TYPE,
    UserUpdated::EVENT_TYPE,
    TwoFactorEnabled::EVENT_TYPE,
    TwoFactorDisabled::EVENT_TYPE,
    AllSessionsRevoked::EVENT_TYPE,
    "oauth.social_identity_linked",
    "oauth.social_identity_unlinked",
    PASSKEY_REGISTERED,
    PASSKEY_REMOVED,
];

/// The type of the event of a registered passkey.
const PASSKEY_REGISTERED: &str = "user.passkey_registered";

/// The type of the event of a removed passkey.
const PASSKEY_REMOVED: &str = "user.passkey_removed";

/// The revocation reason that the password change reports already.
const PASSWORD_CHANGE_REASON: &str = "password_change";

/// What the subscriber needs to queue.
#[derive(Debug, Clone)]
pub struct AccountNotificationSettings {
    /// The kill switch of `ACCOUNT_NOTIFICATIONS_ENABLED`.
    pub enabled: bool,
    /// The topic of the notifications.
    pub topic: String,
}

/// Turns the account events into notifications.
#[derive(Debug, Clone)]
pub struct AccountNotifications {
    queue: Arc<dyn NotificationQueue>,
    settings: AccountNotificationSettings,
}

/// The type of a notification, with its parameters when it has any.
struct Notice {
    kind: &'static str,
    params: Option<Value>,
}

impl Notice {
    const fn plain(kind: &'static str) -> Self {
        Self { kind, params: None }
    }

    fn data(&self) -> Value {
        let code = self.kind.strip_prefix("user.account.").unwrap_or(self.kind);
        self.params.as_ref().map_or_else(
            || json!({ "code": code }),
            |params| json!({ "code": code, "params": params }),
        )
    }
}

/// The notice of an event of `event_type` with `data`, or none when the event has nothing to tell.
fn describe(event_type: &str, data: &Value) -> Option<Notice> {
    match event_type {
        "password.changed" => Some(Notice::plain("user.account.password_changed")),
        "user.password_reset_confirmed" => Some(Notice::plain("user.account.password_reset")),
        "email.changed" => Some(Notice::plain("user.account.email_changed")),
        "user.updated" => data
            .get("fullNameChanged")
            .and_then(Value::as_bool)
            .filter(|changed| *changed)
            .map(|_changed| Notice::plain("user.account.name_changed")),
        "user.two_factor_enabled" => Some(Notice::plain("user.account.two_factor_enabled")),
        "user.two_factor_disabled" => Some(Notice::plain("user.account.two_factor_disabled")),
        "user.all_sessions_revoked" => revoked(data),
        "oauth.social_identity_linked" => social(data, "user.account.social_identity_linked"),
        "oauth.social_identity_unlinked" => social(data, "user.account.social_identity_unlinked"),
        PASSKEY_REGISTERED => Some(Notice::plain("user.account.passkey_registered")),
        PASSKEY_REMOVED => Some(Notice::plain("user.account.passkey_removed")),
        _ => None,
    }
}

/// Nothing to tell when no session was revoked, or when the revocation is the side effect of a
/// password change: `user.account.password_changed` covers it.
fn revoked(data: &Value) -> Option<Notice> {
    let count = data.get("revokedCount").and_then(Value::as_u64)?;
    let reason = data.get("reason").and_then(Value::as_str)?;
    if count == 0 || reason == PASSWORD_CHANGE_REASON {
        return None;
    }
    Some(Notice {
        kind: "user.account.all_sessions_revoked",
        params: Some(json!({ "reason": reason, "revokedCount": count })),
    })
}

/// A link or an unlink names the provider, never the account of the provider.
fn social(data: &Value, kind: &'static str) -> Option<Notice> {
    let provider = data.get("provider").and_then(Value::as_str)?;
    Some(Notice {
        kind,
        params: Some(json!({ "provider": provider })),
    })
}

fn invalid(reason: &str) -> HandlerError {
    HandlerError::Permanent(reason.to_owned())
}

/// The time of the event, from its `occurredAt`.
fn occurred_at(envelope: &Value) -> Result<SystemTime, HandlerError> {
    envelope
        .get("occurredAt")
        .and_then(Value::as_str)
        .and_then(|text| OffsetDateTime::parse(text, &Rfc3339).ok())
        .map(SystemTime::from)
        .ok_or_else(|| invalid("the event has no valid time"))
}

impl AccountNotifications {
    /// The subscriber that queues in `queue` as `settings` say.
    #[must_use]
    pub fn new(queue: Arc<dyn NotificationQueue>, settings: AccountNotificationSettings) -> Self {
        Self { queue, settings }
    }
}

#[async_trait::async_trait]
impl MessageHandler for AccountNotifications {
    async fn handle(&self, message: &ConsumedMessage) -> Result<(), HandlerError> {
        if !self.settings.enabled {
            return Ok(());
        }
        let data = message.envelope.get("data").unwrap_or(&Value::Null);
        let Some(notice) = describe(&message.key.event_type, data) else {
            return Ok(());
        };
        let owner = data
            .get("userId")
            .and_then(Value::as_str)
            .and_then(|text| Uuid::parse(text).ok())
            .ok_or_else(|| invalid("the event has no valid user id"))?;
        let source = EventMetadata {
            event_id: message.key.event_id,
            event_type: notice.kind,
            occurred_at: occurred_at(&message.envelope)?,
        };
        let record = notification_message(
            &self.settings.topic,
            &source,
            notice.kind,
            owner,
            &notice.data(),
        )
        .map_err(|_refused| invalid("the notification cannot be built"))?;
        self.queue.queue(record).await.map_err(|_unavailable| {
            HandlerError::Transient("the notification could not be queued".to_owned())
        })
    }
}

#[cfg(test)]
mod tests;
