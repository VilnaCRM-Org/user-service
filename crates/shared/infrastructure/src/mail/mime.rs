//! The wire form of a mail, built with lettre's message builder: a `multipart/alternative` of a
//! plain text and an HTML part, headers that are not plain ASCII as encoded words, and the
//! `Message-ID` and the boundary taken from the id of the mail so a retry sends the same bytes.
//! lettre encodes every control character of a header value, so a name or a subject that holds a
//! line break cannot start another header.

use lettre::Address;
use lettre::message::header::ContentType;
use lettre::message::{Mailbox, Message, MultiPart, SinglePart};
use shared_domain::port::mail::RenderedMail;
use time::OffsetDateTime;

/// The `From` of every mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sender {
    mailbox: Mailbox,
}

/// The mail cannot be written: its date is before the epoch, or lettre refuses the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the mail cannot be written as a message")]
pub(super) struct NotComposable;

impl Sender {
    /// `Name <address>` or a bare address; `None` for anything else.
    #[must_use]
    pub(super) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let Some((name, rest)) = text.rsplit_once('<') else {
            return Some(Self {
                mailbox: Mailbox::new(None, text.parse().ok()?),
            });
        };
        let name = name.trim();
        let name = name
            .strip_prefix('"')
            .and_then(|quoted| quoted.strip_suffix('"'))
            .unwrap_or(name);
        if name.chars().any(char::is_control) {
            return None;
        }
        Some(Self {
            mailbox: Mailbox::new(
                (!name.is_empty()).then(|| name.to_owned()),
                rest.strip_suffix('>')?.parse().ok()?,
            ),
        })
    }

    /// The address of the envelope sender.
    #[must_use]
    pub(super) const fn address(&self) -> &Address {
        &self.mailbox.email
    }
}

/// The boundary of the mail, from its id.
fn boundary(message_id: &str) -> String {
    let stem: String = message_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    format!("=_vilnacrm_{stem}")
}

/// The message of `mail` from `sender` to `to`, dated `date`.
///
/// # Errors
///
/// [`NotComposable`] when `date` is before the epoch, which a `Date` header cannot hold (the year 9999 is the last of `OffsetDateTime`).
pub(super) fn compose(
    sender: &Sender,
    to: &Address,
    mail: &RenderedMail,
    date: OffsetDateTime,
) -> Result<Vec<u8>, NotComposable> {
    if date < OffsetDateTime::UNIX_EPOCH {
        return Err(NotComposable);
    }
    let body = MultiPart::alternative()
        .boundary(boundary(&mail.message_id))
        .singlepart(
            SinglePart::builder()
                .header(ContentType::TEXT_PLAIN)
                .body(mail.text.clone()),
        )
        .singlepart(
            SinglePart::builder()
                .header(ContentType::TEXT_HTML)
                .body(mail.html.clone()),
        );
    let message = Message::builder()
        .from(sender.mailbox.clone())
        .to(Mailbox::new(None, to.clone()))
        .subject(mail.subject.as_str())
        .date(date.into())
        .message_id(Some(format!("<{}>", mail.message_id)))
        .multipart(body)
        .ok()
        .ok_or(NotComposable)?;
    Ok(message.formatted())
}

#[cfg(test)]
mod tests;
