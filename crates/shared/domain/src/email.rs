//! E-mail address value object.

/// The longest address that the service accepts, in characters.
pub const MAX_EMAIL_LENGTH: usize = 255;

/// The longest label of the domain part.
const MAX_LABEL_LENGTH: usize = 63;

/// The characters other than letters and digits that the local part may hold.
const LOCAL_SYMBOLS: &str = ".!#$%&'*+/=?^_`{|}~-";

/// The text is not an e-mail address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{value}` is not a valid e-mail address")]
pub struct InvalidEmail {
    /// The rejected text.
    pub value: String,
}

/// A valid e-mail address in its canonical form: trimmed and lower case.
///
/// The accepted syntax is the one of the HTML5 e-mail input, which the PHP service enforced.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NormalizedEmail(String);

impl NormalizedEmail {
    /// Validates the trimmed text and returns its lower-case form.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidEmail`] when the trimmed text is empty, longer than
    /// [`MAX_EMAIL_LENGTH`] characters or not an address; the text is never normalised first.
    pub fn parse(value: &str) -> Result<Self, InvalidEmail> {
        let trimmed = value.trim();
        if is_address(trimmed) {
            Ok(Self(trimmed.to_lowercase()))
        } else {
            Err(InvalidEmail {
                value: value.to_owned(),
            })
        }
    }

    /// The canonical text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for NormalizedEmail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether `text` is `local@domain` with a valid local part and a valid domain.
fn is_address(text: &str) -> bool {
    text.chars().count() <= MAX_EMAIL_LENGTH
        && text
            .split_once('@')
            .is_some_and(|(local, domain)| is_local(local) && is_domain(domain))
}

fn is_local(local: &str) -> bool {
    !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || LOCAL_SYMBOLS.contains(c))
}

fn is_domain(domain: &str) -> bool {
    domain.split('.').all(is_label)
}

fn is_label(label: &str) -> bool {
    let edges_are_alphanumeric = label
        .chars()
        .next()
        .zip(label.chars().next_back())
        .is_some_and(|(first, last)| first.is_ascii_alphanumeric() && last.is_ascii_alphanumeric());
    edges_are_alphanumeric
        && label.len() <= MAX_LABEL_LENGTH
        && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[cfg(test)]
mod tests;
