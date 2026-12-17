//! The initials of a user.

/// The longest accepted initials, in characters.
pub const MAX_LENGTH: usize = 255;

/// One rule of the initials policy that the text breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InitialsViolation {
    /// The text is longer than [`MAX_LENGTH`] characters.
    TooLong,
    /// The first character is an ASCII digit.
    StartsWithNumber,
    /// The text holds no character other than white space.
    OnlySpaces,
}

impl InitialsViolation {
    /// The translation key of the violation message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::TooLong => "initials.invalid.length",
            Self::StartsWithNumber => "initials.starts_with_number",
            Self::OnlySpaces => "initials.spaces",
        }
    }
}

/// The text breaks the initials policy; the violations come in the order of the PHP constraint:
/// length, leading digit, white space only.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the initials break the initials policy")]
pub struct InitialsError {
    violations: Vec<InitialsViolation>,
}

impl InitialsError {
    /// The broken rules, never empty.
    #[must_use]
    pub fn violations(&self) -> &[InitialsViolation] {
        &self.violations
    }

    /// The translation keys of the broken rules.
    #[must_use]
    pub fn message_keys(&self) -> Vec<&'static str> {
        self.violations
            .iter()
            .map(|violation| violation.message_key())
            .collect()
    }
}

/// Initials that satisfy the policy: at most 255 characters, not starting with a digit and not
/// made of white space only.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Initials(String);

impl Initials {
    /// Checks `value` against the policy; the text is kept as it is, never trimmed.
    ///
    /// # Errors
    ///
    /// Returns [`InitialsError`] with every broken rule.
    pub fn parse(value: &str) -> Result<Self, InitialsError> {
        let rules = [
            (
                value.chars().count() > MAX_LENGTH,
                InitialsViolation::TooLong,
            ),
            (
                value.starts_with(|c: char| c.is_ascii_digit()),
                InitialsViolation::StartsWithNumber,
            ),
            (
                value.chars().all(is_pcre_space),
                InitialsViolation::OnlySpaces,
            ),
        ];
        let violations: Vec<_> = rules
            .into_iter()
            .filter_map(|(broken, violation)| broken.then_some(violation))
            .collect();
        if violations.is_empty() {
            Ok(Self(value.to_owned()))
        } else {
            Err(InitialsError { violations })
        }
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Initials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The characters that the PCRE class `\s` matches without the unicode flag: space, tab, line
/// feed, vertical tab, form feed and carriage return.
const fn is_pcre_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r')
}

#[cfg(test)]
mod tests;
