//! The records of the retry and dead-letter topics, and the scrubbing of an error message.

use shared_domain::port::consumption::IncomingRecord;
use shared_domain::port::messaging::OutgoingRecord;
use shared_domain::value_object::uuid::Uuid;

/// Number of failed handling attempts of the message.
pub const HEADER_ATTEMPTS: &str = "x-attempts";
/// `transient`, `permanent` or `invalid`.
pub const HEADER_ERROR_CLASS: &str = "x-error-class";
/// The scrubbed message of the last failure.
pub const HEADER_ERROR_MESSAGE: &str = "x-error-message";
/// The topic the message was first read from.
pub const HEADER_ORIGINAL_TOPIC: &str = "x-original-topic";

const RETRY_SUFFIX: &str = ".retry";
const DEAD_LETTER_SUFFIX: &str = ".dlq";

/// The longest scrubbed error message, in characters.
const MESSAGE_LIMIT: usize = 200;

/// The shortest word that looks like a secret when it has no space and only token characters.
const SECRET_LENGTH: usize = 24;

/// The retry topic of `topic`.
#[must_use]
pub fn retry_topic(topic: &str) -> String {
    format!("{}{RETRY_SUFFIX}", base_topic(topic))
}

/// The dead-letter topic of `topic`.
#[must_use]
pub fn dead_letter_topic(topic: &str) -> String {
    format!("{}{DEAD_LETTER_SUFFIX}", base_topic(topic))
}

/// `topic` without a `.retry` or `.dlq` suffix.
#[must_use]
pub fn base_topic(topic: &str) -> &str {
    topic
        .strip_suffix(RETRY_SUFFIX)
        .or_else(|| topic.strip_suffix(DEAD_LETTER_SUFFIX))
        .unwrap_or(topic)
}

/// The failed attempts that the record carries: 0 for a record that was never retried.
#[must_use]
pub fn attempts_of(record: &IncomingRecord) -> u32 {
    record
        .header_text(HEADER_ATTEMPTS)
        .and_then(|text| text.parse().ok())
        .unwrap_or(0)
}

/// The headers of `record` without those named in `dropped`.
fn kept_headers(record: &IncomingRecord, dropped: &[&str]) -> Vec<(String, Vec<u8>)> {
    record
        .headers
        .iter()
        .filter(|(name, _)| !dropped.contains(&name.as_str()))
        .cloned()
        .collect()
}

/// The topic the message belongs to: the header `x-original-topic`, else the base of its topic.
fn original_topic(record: &IncomingRecord) -> String {
    record
        .header_text(HEADER_ORIGINAL_TOPIC)
        .map_or_else(|| base_topic(&record.topic).to_owned(), str::to_owned)
}

/// The record that carries `record` to its retry topic after `attempts` failures.
#[must_use]
pub fn retry_record(record: &IncomingRecord, attempts: u32) -> OutgoingRecord {
    let original = original_topic(record);
    let mut headers = kept_headers(record, &[HEADER_ATTEMPTS, HEADER_ORIGINAL_TOPIC]);
    headers.push((
        HEADER_ATTEMPTS.to_owned(),
        attempts.to_string().into_bytes(),
    ));
    headers.push((
        HEADER_ORIGINAL_TOPIC.to_owned(),
        original.clone().into_bytes(),
    ));
    OutgoingRecord {
        topic: retry_topic(&original),
        key: record.key.clone(),
        payload: record.payload.clone(),
        headers,
    }
}

/// The record that parks `record` in its dead-letter topic: `x-error-class`, the scrubbed
/// `x-error-message` and `x-attempts` are added, and `x-event-id` and `x-event-type` stay.
#[must_use]
pub fn dead_letter_record(
    record: &IncomingRecord,
    attempts: u32,
    class: &str,
    message: &str,
) -> OutgoingRecord {
    let original = original_topic(record);
    let mut headers = kept_headers(
        record,
        &[
            HEADER_ATTEMPTS,
            HEADER_ERROR_CLASS,
            HEADER_ERROR_MESSAGE,
            HEADER_ORIGINAL_TOPIC,
        ],
    );
    headers.push((
        HEADER_ATTEMPTS.to_owned(),
        attempts.to_string().into_bytes(),
    ));
    headers.push((HEADER_ERROR_CLASS.to_owned(), class.as_bytes().to_vec()));
    headers.push((HEADER_ERROR_MESSAGE.to_owned(), scrub(message).into_bytes()));
    headers.push((
        HEADER_ORIGINAL_TOPIC.to_owned(),
        original.clone().into_bytes(),
    ));
    OutgoingRecord {
        topic: dead_letter_topic(&original),
        key: record.key.clone(),
        payload: record.payload.clone(),
        headers,
    }
}

/// The record that puts a dead letter back on its original topic: same key, value,
/// `x-event-id` and `x-event-type`, with a fresh count of attempts.
#[must_use]
pub fn redriven_record(record: &IncomingRecord) -> OutgoingRecord {
    OutgoingRecord {
        topic: original_topic(record),
        key: record.key.clone(),
        payload: record.payload.clone(),
        headers: kept_headers(
            record,
            &[
                HEADER_ATTEMPTS,
                HEADER_ERROR_CLASS,
                HEADER_ERROR_MESSAGE,
                HEADER_ORIGINAL_TOPIC,
            ],
        ),
    }
}

/// Whether the word names a credential or an address: an `@`, or a `name=value` or `name:value`
/// pair whose name says it is a secret.
fn is_named_secret(word: &str) -> bool {
    const NAMES: [&str; 6] = [
        "password",
        "passwd",
        "secret",
        "token",
        "key",
        "authorization",
    ];
    let lower = word.to_ascii_lowercase();
    let paired = lower.contains('=') || lower.contains(':');
    word.contains('@') || (paired && NAMES.iter().any(|name| lower.contains(name)))
}

/// Whether the word is a long run of token characters that is not a UUID.
fn looks_like_token(word: &str) -> bool {
    let token = |character: char| character.is_ascii_alphanumeric() || "-_.+/=".contains(character);
    word.chars().count() >= SECRET_LENGTH && word.chars().all(token) && Uuid::parse(word).is_err()
}

/// The message with every word that can hold a secret or an address replaced by `[redacted]`,
/// control characters dropped and at most 200 characters.
#[must_use]
pub fn scrub(message: &str) -> String {
    let words: Vec<&str> = message
        .split_whitespace()
        .map(|word| {
            if is_named_secret(word) || looks_like_token(word) {
                "[redacted]"
            } else {
                word
            }
        })
        .collect();
    words
        .join(" ")
        .chars()
        .filter(|character| !character.is_control())
        .take(MESSAGE_LIMIT)
        .collect()
}

#[cfg(test)]
mod tests;
