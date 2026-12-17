//! The wire form of a mail, written here and not by lettre's `builder` feature: that feature
//! pulls in `quoted_printable`, whose 0BSD licence the repository does not allow. Every body is
//! base64, every header that is not plain ASCII is an encoded word, so no other encoder is needed.

use std::str::from_utf8;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use lettre::Address;
use shared_domain::port::mail::RenderedMail;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc2822;

/// The longest run of bytes of one encoded word: the word stays under the 75 characters of a line.
const WORD_BYTES: usize = 45;
/// The width of a line of base64.
const LINE: usize = 76;

/// The `From` of every mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sender {
    name: Option<String>,
    address: Address,
}

/// The date of a mail is outside what a `Date` header can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the date of the mail cannot be written as a Date header")]
pub(super) struct DateOutOfRange;

impl Sender {
    /// `Name <address>` or a bare address; `None` for anything else.
    #[must_use]
    pub(super) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let Some((name, rest)) = text.rsplit_once('<') else {
            return Some(Self {
                name: None,
                address: text.parse().ok()?,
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
            name: (!name.is_empty()).then(|| name.to_owned()),
            address: rest.strip_suffix('>')?.parse().ok()?,
        })
    }

    /// The address of the envelope sender.
    #[must_use]
    pub(super) const fn address(&self) -> &Address {
        &self.address
    }

    fn header(&self) -> String {
        self.name.as_ref().map_or_else(
            || self.address.to_string(),
            |name| format!("{} <{}>", display_name(name), self.address),
        )
    }
}

/// A plain name as a quoted string, any other as encoded words.
fn display_name(name: &str) -> String {
    if name.is_ascii() {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        encoded_words(name)
    }
}

/// `text` as a header value: unchanged when it is plain ASCII, encoded words otherwise. A control
/// character (a line break among them) is a space, so a value never ends its header.
fn encoded_words(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    if text.is_ascii() {
        return text;
    }
    let mut words = Vec::new();
    let mut chunk = String::new();
    for character in text.chars() {
        if chunk.len().saturating_add(character.len_utf8()) > WORD_BYTES {
            words.push(word(&chunk));
            chunk.clear();
        }
        chunk.push(character);
    }
    words.push(word(&chunk));
    words.join("\r\n ")
}

fn word(chunk: &str) -> String {
    format!("=?UTF-8?B?{}?=", STANDARD.encode(chunk))
}

/// `body` as base64 in lines of at most 76 characters.
fn wrapped(body: &str) -> String {
    STANDARD
        .encode(body)
        .as_bytes()
        .chunks(LINE)
        .filter_map(|line| from_utf8(line).ok())
        .collect::<Vec<_>>()
        .join("\r\n")
}

fn part(boundary: &str, content_type: &str, body: &str) -> String {
    format!(
        "--{boundary}\r\nContent-Type: {content_type}; charset=utf-8\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        wrapped(body)
    )
}

/// The boundary of the mail: base64 never holds `=_`, so no body can contain it.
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
/// [`DateOutOfRange`] when `date` cannot be a `Date` header.
pub(super) fn compose(
    sender: &Sender,
    to: &Address,
    mail: &RenderedMail,
    date: OffsetDateTime,
) -> Result<Vec<u8>, DateOutOfRange> {
    let date = date.format(&Rfc2822).map_err(|_error| DateOutOfRange)?;
    let boundary = boundary(&mail.message_id);
    let head = format!(
        "From: {}\r\nTo: {to}\r\nSubject: {}\r\nDate: {date}\r\nMessage-ID: <{}>\r\n\
         MIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=\"{boundary}\"\r\n\r\n",
        sender.header(),
        encoded_words(&mail.subject),
        mail.message_id,
    );
    let message = [
        head,
        part(&boundary, "text/plain", &mail.text),
        part(&boundary, "text/html", &mail.html),
        format!("--{boundary}--\r\n"),
    ]
    .concat();
    Ok(message.into_bytes())
}

#[cfg(test)]
mod tests;
