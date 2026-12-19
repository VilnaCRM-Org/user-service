//! The JSON envelopes of `user.events.v1` and `notifications`.
//!
//! `user.events.v1`: `{"id","type","occurredAt","data"}` with `id` the identifier of the domain
//! event (a UUID v7 from the identifier port) and the user id as the record key. `notifications`
//! keeps the envelope of the PHP `BusEnvelope`: `{"id","type","occurredAt","userId","data"}` with `id`
//! the UUID v5 of `<event id>|<type>` (so one domain event always gets the same id), at most
//! 64 KiB. Neither carries an e-mail address, a token or a secret.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use shared_domain::event::{DomainEvent, EventMetadata};
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::value_object::uuid::Uuid;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// The largest record value the consumers read.
pub const RECORD_MAX_BYTES: usize = 65_536;

/// The longest event type.
pub const TYPE_MAX_LENGTH: usize = 128;

/// Namespace of the name-based ids of the notification envelopes. Never change it: the ids of the
/// PHP service were built with it.
pub const NOTIFICATION_NAMESPACE: uuid::Uuid =
    uuid::Uuid::from_u128(0xb73f_fec5_4b35_42d6_af14_8d81_d308_5689);

/// Parts of a member name that mark a value the envelopes never carry.
const FORBIDDEN_MEMBERS: [&str; 4] = ["email", "token", "password", "secret"];

/// Why an envelope was not built.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    /// The event type is not lower-case words joined by `.`, `_` or `-`, or it is too long.
    #[error("the event type is not valid")]
    InvalidType,
    /// The record is larger than the consumers read.
    #[error("the record is {size} bytes, above the limit of {limit}")]
    TooLarge {
        /// Size of the record in bytes.
        size: usize,
        /// The limit in bytes.
        limit: usize,
    },
    /// `data` has a member that names an e-mail address, a token, a password or a secret.
    #[error("the data has a member that must never be published")]
    ForbiddenMember,
    /// The time of the event is before 1970 or after the year 9999.
    #[error("the time of the event cannot be written")]
    Time,
}

#[derive(Serialize)]
struct EventRecord<'a> {
    id: String,
    #[serde(rename = "type")]
    event_type: &'a str,
    #[serde(rename = "occurredAt")]
    occurred_at: &'a str,
    data: &'a Value,
}

#[derive(Serialize)]
struct NotificationRecord<'a> {
    id: String,
    #[serde(rename = "type")]
    event_type: &'a str,
    #[serde(rename = "occurredAt")]
    occurred_at: &'a str,
    #[serde(rename = "userId")]
    user_id: String,
    data: &'a Value,
}

/// The outbox message of a domain event for `topic`: key = the aggregate (user) id, envelope id =
/// the event id.
///
/// # Errors
///
/// [`EnvelopeError`] when the type, the data or the time is not acceptable.
pub fn user_event_message(
    topic: &str,
    event: &dyn DomainEvent,
    data: &Value,
) -> Result<OutboxMessage, EnvelopeError> {
    let metadata = event.metadata();
    check_type(metadata.event_type)?;
    check_data(data)?;
    let occurred_at = format_time(metadata.occurred_at)?;
    let payload = serde_json::to_string(&EventRecord {
        id: metadata.event_id.to_string(),
        event_type: metadata.event_type,
        occurred_at: &occurred_at,
        data,
    })
    .unwrap_or_default();
    Ok(OutboxMessage {
        id: metadata.event_id,
        topic: topic.to_owned(),
        key: event.aggregate_id().to_string(),
        event_type: metadata.event_type.to_owned(),
        payload,
        occurred_at: metadata.occurred_at,
    })
}

/// The outbox message of an account notification of `user_id` raised by the event `source`.
///
/// # Errors
///
/// [`EnvelopeError`] when the type, the data or the time is not acceptable, or when the record is
/// above [`RECORD_MAX_BYTES`].
pub fn notification_message(
    topic: &str,
    source: &EventMetadata,
    notification_type: &str,
    user_id: Uuid,
    data: &Value,
) -> Result<OutboxMessage, EnvelopeError> {
    check_type(notification_type)?;
    check_data(data)?;
    let occurred_at = format_time(source.occurred_at)?;
    let id = notification_id(source.event_id, notification_type);
    let payload = serde_json::to_string(&NotificationRecord {
        id: id.to_string(),
        event_type: notification_type,
        occurred_at: &occurred_at,
        user_id: user_id.to_string(),
        data,
    })
    .unwrap_or_default();
    if payload.len() > RECORD_MAX_BYTES {
        return Err(EnvelopeError::TooLarge {
            size: payload.len(),
            limit: RECORD_MAX_BYTES,
        });
    }
    Ok(OutboxMessage {
        id,
        topic: topic.to_owned(),
        key: user_id.to_string(),
        event_type: notification_type.to_owned(),
        payload,
        occurred_at: source.occurred_at,
    })
}

/// The envelope id of a notification: the UUID v5 of `<event id>|<type>` in
/// [`NOTIFICATION_NAMESPACE`].
#[must_use]
pub fn notification_id(event_id: Uuid, notification_type: &str) -> Uuid {
    let name = format!("{event_id}|{notification_type}");
    Uuid::from_uuid(uuid::Uuid::new_v5(&NOTIFICATION_NAMESPACE, name.as_bytes()))
}

fn check_type(event_type: &str) -> Result<(), EnvelopeError> {
    let words_ok = event_type.split(['.', '_', '-']).all(|word| {
        !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    });
    let starts_with_letter = event_type.starts_with(|c: char| c.is_ascii_lowercase());
    if words_ok && starts_with_letter && event_type.len() <= TYPE_MAX_LENGTH {
        Ok(())
    } else {
        Err(EnvelopeError::InvalidType)
    }
}

fn check_data(data: &Value) -> Result<(), EnvelopeError> {
    let forbidden = match data {
        Value::Object(members) => members.iter().any(|(name, value)| {
            let lowered = name.to_ascii_lowercase();
            FORBIDDEN_MEMBERS.iter().any(|part| lowered.contains(part))
                || check_data(value).is_err()
        }),
        Value::Array(items) => items.iter().any(|item| check_data(item).is_err()),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    };
    if forbidden {
        Err(EnvelopeError::ForbiddenMember)
    } else {
        Ok(())
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ`: RFC 3339 in UTC, whole seconds. A time before 1970 or after the year 9999
/// is refused.
fn format_time(time: SystemTime) -> Result<String, EnvelopeError> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .and_then(|seconds| {
            OffsetDateTime::UNIX_EPOCH.checked_add(time::Duration::seconds(seconds))
        })
        .and_then(|moment| moment.format(&Rfc3339).ok())
        .ok_or(EnvelopeError::Time)
}

#[cfg(test)]
mod tests;
