//! The password policy of a new or changed password.

/// The shortest accepted password, in characters.
pub const MIN_LENGTH: usize = 8;

/// The longest accepted password, in characters.
pub const MAX_LENGTH: usize = 64;

/// One rule of the password policy that a password breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PasswordViolation {
    /// The password is shorter than [`MIN_LENGTH`] or longer than [`MAX_LENGTH`] characters.
    Length,
    /// The password holds no digit.
    MissingNumber,
    /// The password holds no upper-case letter.
    MissingUppercase,
}

impl PasswordViolation {
    /// The translation key of the violation message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Length => "password.invalid.length",
            Self::MissingNumber => "password.missing.number",
            Self::MissingUppercase => "password.missing.uppercase",
        }
    }
}

/// The password breaks the policy; the violations come in the order of the PHP constraint: length,
/// digit, upper-case letter.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the password breaks the password policy")]
pub struct PasswordPolicyError {
    violations: Vec<PasswordViolation>,
}

impl PasswordPolicyError {
    /// The broken rules, never empty.
    #[must_use]
    pub fn violations(&self) -> &[PasswordViolation] {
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

/// A plain-text password that satisfies the policy: 8 to 64 characters with at least one digit and
/// one upper-case ASCII letter.
///
/// The text is secret: [`Debug`] never prints it.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    /// Checks `value` against the policy.
    ///
    /// # Errors
    ///
    /// Returns [`PasswordPolicyError`] with every broken rule.
    pub fn parse(value: &str) -> Result<Self, PasswordPolicyError> {
        let violations = violations_of(value);
        if violations.is_empty() {
            Ok(Self(value.to_owned()))
        } else {
            Err(PasswordPolicyError { violations })
        }
    }

    /// The plain text, for hashing.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(<redacted>)")
    }
}

fn violations_of(value: &str) -> Vec<PasswordViolation> {
    let length = value.chars().count();
    let rules = [
        (
            !(MIN_LENGTH..=MAX_LENGTH).contains(&length),
            PasswordViolation::Length,
        ),
        (
            !value.bytes().any(|byte| byte.is_ascii_digit()),
            PasswordViolation::MissingNumber,
        ),
        (
            !value.bytes().any(|byte| byte.is_ascii_uppercase()),
            PasswordViolation::MissingUppercase,
        ),
    ];
    rules
        .into_iter()
        .filter_map(|(broken, violation)| broken.then_some(violation))
        .collect()
}

#[cfg(test)]
mod tests;
