//! The JSON envelope of the events topic: `{"id","type","occurredAt","data"}`.
//!
//! `id` is the identifier of the domain event (a UUID v7 from the identifier port) and the record
//! key is the aggregate id. No envelope carries an e-mail address, a token or a secret.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use shared_domain::DomainEvent;
use shared_domain::port::messaging::RecordTooLarge;
use shared_domain::port::outbox::OutboxMessage;

/// The longest event type.
pub const TYPE_MAX_LENGTH: usize = 128;

/// The last second of the year 9999, the last time RFC 3339 can write.
const LAST_SECOND: u64 = 253_402_300_799;

/// Parts of a member name that mark a value the envelopes never carry.
const FORBIDDEN_MEMBERS: [&str; 4] = ["email", "token", "password", "secret"];

/// Why an envelope was not built.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    /// The event type is not lower-case words joined by `.`, `_` or `-`, or it is too long.
    #[error("the event type is not valid")]
    InvalidType,
    /// The event is larger than the consumers read.
    #[error(transparent)]
    TooLarge(#[from] RecordTooLarge),
    /// `data` is not a JSON object, which the envelope contract of the platform requires.
    #[error("the data is not a JSON object")]
    DataNotAnObject,
    /// `data` has a member that names an e-mail address, a token, a password or a secret.
    #[error("the data has a member that must never be published")]
    ForbiddenMember,
    /// The time of the event is before 1970 or after the year 9999.
    #[error("the time of the event cannot be written")]
    Time,
}

#[derive(Serialize)]
struct Envelope<'a> {
    id: String,
    #[serde(rename = "type")]
    event_type: &'a str,
    #[serde(rename = "occurredAt")]
    occurred_at: &'a str,
    data: &'a Value,
}

/// The message of a domain event for `topic`: key = the aggregate id, envelope id = the event id.
///
/// # Errors
///
/// [`EnvelopeError`] when the type, the data, the time or the size is not acceptable.
pub fn event_message(
    topic: &str,
    event: &dyn DomainEvent,
    data: &Value,
    trace_parent: Option<String>,
) -> Result<OutboxMessage, EnvelopeError> {
    let event_type = event.event_name();
    check_type(event_type)?;
    check_data(data)?;
    let occurred_at = format_time(event.occurred_at())?;
    let payload = serde_json::to_string(&Envelope {
        id: event.event_id().to_string(),
        event_type,
        occurred_at: &occurred_at,
        data,
    })
    .unwrap_or_default();
    let message = OutboxMessage {
        id: event.event_id(),
        topic: topic.to_owned(),
        key: event.aggregate_id().to_string(),
        event_type: event_type.to_owned(),
        payload,
        trace_parent,
    };
    message.check_size()?;
    Ok(message)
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
    if data.is_object() {
        check_members(data)
    } else {
        Err(EnvelopeError::DataNotAnObject)
    }
}

fn check_members(data: &Value) -> Result<(), EnvelopeError> {
    let forbidden = match data {
        Value::Object(members) => members.iter().any(|(name, value)| {
            let lowered = name.to_ascii_lowercase();
            FORBIDDEN_MEMBERS.iter().any(|part| lowered.contains(part))
                || check_members(value).is_err()
        }),
        Value::Array(items) => items.iter().any(|item| check_members(item).is_err()),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    };
    if forbidden {
        Err(EnvelopeError::ForbiddenMember)
    } else {
        Ok(())
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ`: RFC 3339 in UTC, whole seconds.
fn format_time(time: SystemTime) -> Result<String, EnvelopeError> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .filter(|since| since.as_secs() <= LAST_SECOND)
        .map(|_since| humantime::format_rfc3339_seconds(time).to_string())
        .ok_or(EnvelopeError::Time)
}

#[cfg(test)]
mod contract;
#[cfg(test)]
mod tests;
