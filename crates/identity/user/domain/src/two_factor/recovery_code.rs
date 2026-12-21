//! The recovery code: the entity, the format and the pure part of the generator.

use std::time::SystemTime;

/// How many codes a batch holds.
pub const COUNT: usize = 8;

/// The length of each of the two segments of a code.
pub const SEGMENT_LENGTH: usize = 4;

/// The characters of a code: 36, so the largest unbiased byte value is 251.
const ALPHABET: &[u8; 36] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// The first byte value that is not used, so that `byte % 36` is uniform.
const FIRST_REJECTED_BYTE: u8 = 252;

/// A recovery code as stored: only its hash is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryCode {
    /// The identifier of the code.
    pub id: String,
    /// The owner.
    pub user_id: String,
    /// The Argon2id hash of the lower-cased code.
    pub code_hash: String,
    /// When the code was spent.
    pub used_at: Option<SystemTime>,
}

impl RecoveryCode {
    /// An unused code.
    #[must_use]
    pub const fn new(id: String, user_id: String, code_hash: String) -> Self {
        Self {
            id,
            user_id,
            code_hash,
            used_at: None,
        }
    }

    /// Whether the code was spent.
    #[must_use]
    pub const fn is_used(&self) -> bool {
        self.used_at.is_some()
    }

    /// Marks the code spent at `at`.
    pub const fn mark_as_used(&mut self, at: SystemTime) {
        self.used_at = Some(at);
    }
}

/// Whether `code` has the shape `XXXX-XXXX` of letters and digits, in either case.
#[must_use]
pub fn is_valid_format(code: &str) -> bool {
    let is_segment = |segment: &str| {
        segment.len() == SEGMENT_LENGTH && segment.bytes().all(|byte| byte.is_ascii_alphanumeric())
    };
    code.split_once('-')
        .is_some_and(|(left, right)| is_segment(left) && is_segment(right))
}

/// Builds a code from random bytes by rejection sampling.
///
/// Every character is equally likely. Bytes beyond the eight that a code needs are ignored; `None`
/// when too few bytes are usable, and the caller then draws more.
#[must_use]
pub fn code_from_bytes(bytes: &[u8]) -> Option<String> {
    let characters: Vec<char> = bytes
        .iter()
        .filter(|byte| **byte < FIRST_REJECTED_BYTE)
        .take(SEGMENT_LENGTH * 2)
        .filter_map(|byte| {
            usize::from(*byte)
                .checked_rem(ALPHABET.len())
                .and_then(|index| ALPHABET.get(index))
        })
        .map(|character| char::from(*character))
        .collect();
    if characters.len() < SEGMENT_LENGTH * 2 {
        return None;
    }
    let (left, right) = characters.split_at(SEGMENT_LENGTH);
    Some(format!(
        "{}-{}",
        left.iter().collect::<String>(),
        right.iter().collect::<String>()
    ))
}

/// Creates new recovery codes.
pub trait RecoveryCodeGenerator: std::fmt::Debug + Send + Sync {
    /// One new code of the form `XXXX-XXXX` in upper-case letters and digits.
    fn generate(&self) -> String;
}

#[cfg(test)]
mod tests;
