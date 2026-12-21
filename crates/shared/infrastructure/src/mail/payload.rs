//! The payload of a mail intent: what is encrypted, how it is encoded and how a delivery is
//! named.
//!
//! The encrypted text holds everything personal (the recipient, the texts and the raw token);
//! the columns of the row hold only the identity of the delivery and the hash of the token.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use shared_domain::i18n::Locale;
use shared_domain::port::mail::{DeliveryKey, MailIntent, MailTemplate, TokenReference};

/// The payload is not what an intent produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the mail payload is not a mail intent")]
pub struct PayloadError;

/// The text that binds a payload to its row: the identity of the delivery.
#[must_use]
pub fn associated_data(key: &DeliveryKey) -> Vec<u8> {
    format!(
        "{}|{}|{}|{}",
        key.event_id.as_uuid(),
        key.event_type,
        key.subscriber,
        key.role
    )
    .into_bytes()
}

/// The `Message-ID` of every attempt of a delivery, without angle brackets.
///
/// It is the first 32 hex digits of the SHA-256 of the identity, at `domain`. A relay that takes
/// the delivery over sends the same id, so a receiver can drop the duplicate.
#[must_use]
pub fn message_id(key: &DeliveryKey, domain: &str) -> String {
    let digest = Sha256::digest(associated_data(key));
    let local = digest
        .iter()
        .take(16)
        .fold(String::new(), |mut text, byte| {
            push_hex(&mut text, *byte);
            text
        });
    format!("{local}@{domain}")
}

fn push_hex(text: &mut String, byte: u8) {
    for nibble in [byte >> 4, byte & 0x0f] {
        text.push(char::from_digit(u32::from(nibble), 16).unwrap_or('0'));
    }
}

/// The JSON that is encrypted for `intent`.
#[must_use]
pub fn encode(intent: &MailIntent) -> Vec<u8> {
    json!({
        "recipient": intent.recipient,
        "locale": intent.locale.code(),
        "template": intent.template.name(),
        "subject_key": intent.subject_key,
        "text_key": intent.text_key,
        "variables": intent.variables,
    })
    .to_string()
    .into_bytes()
}

/// The intent of a decrypted payload, with the identity and the token of its row.
///
/// # Errors
///
/// [`PayloadError`] when a field is missing or of the wrong type.
pub fn decode(
    bytes: &[u8],
    key: DeliveryKey,
    token: Option<TokenReference>,
) -> Result<MailIntent, PayloadError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_error| PayloadError)?;
    let text = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or(PayloadError)
    };
    Ok(MailIntent {
        key,
        recipient: text("recipient")?,
        locale: Locale::from_tag(&text("locale")?).ok_or(PayloadError)?,
        template: MailTemplate::from_name(&text("template")?).ok_or(PayloadError)?,
        subject_key: text("subject_key")?,
        text_key: text("text_key")?,
        variables: variables(value.get("variables"))?,
        token,
    })
}

fn variables(value: Option<&Value>) -> Result<BTreeMap<String, String>, PayloadError> {
    value
        .and_then(Value::as_object)
        .ok_or(PayloadError)?
        .iter()
        .map(|(name, value)| {
            value
                .as_str()
                .map(|text| (name.clone(), text.to_owned()))
                .ok_or(PayloadError)
        })
        .collect()
}

#[cfg(test)]
mod tests;
