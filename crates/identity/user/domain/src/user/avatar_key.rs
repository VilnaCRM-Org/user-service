//! The storage key of an avatar.

/// The length of the hexadecimal part of a key.
const HEX_LENGTH: usize = 32;

/// The suffix of every key.
const SUFFIX: &str = ".webp";

/// The text is not an avatar key.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{value}` is not an avatar key")]
pub struct InvalidAvatarKey {
    /// The rejected text.
    pub value: String,
}

/// The key of a stored avatar: 32 lower-case hexadecimal characters and `.webp`, which is the PHP
/// pattern `[a-f0-9]{32}\.webp`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AvatarKey(String);

impl AvatarKey {
    /// Checks that `value` has the key form.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidAvatarKey`] for any other text.
    pub fn parse(value: &str) -> Result<Self, InvalidAvatarKey> {
        let is_key = value.strip_suffix(SUFFIX).is_some_and(|name| {
            name.len() == HEX_LENGTH
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        });
        if is_key {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidAvatarKey {
                value: value.to_owned(),
            })
        }
    }

    /// The key that carries the 128 bits of `id` as 32 lower-case hexadecimal characters.
    #[must_use]
    pub fn from_uuid(id: shared_domain::Uuid) -> Self {
        Self(format!("{}{SUFFIX}", id.as_uuid().simple()))
    }

    /// The key text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for AvatarKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests;
