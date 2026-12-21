//! Social identity provider double.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

/// The profile a provider returns for an authorisation code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderProfile {
    /// The identifier of the account at the provider.
    pub subject: String,
    /// The e-mail address of the account, when the provider shares it.
    pub email: Option<String>,
    /// The display name of the account.
    pub name: String,
}

/// Why an exchange failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderError {
    /// The provider does not know the code.
    UnknownCode,
    /// The provider cannot be reached: the failure of a double built with [`FakeProvider::failing`].
    Unavailable,
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnknownCode => "the provider rejected the code",
            Self::Unavailable => "the provider is unavailable",
        })
    }
}

impl std::error::Error for ProviderError {}

/// A social identity provider that exchanges the codes it was taught for profiles.
#[derive(Debug)]
pub struct FakeProvider {
    profiles: Mutex<BTreeMap<String, ProviderProfile>>,
    failing: bool,
}

impl FakeProvider {
    /// A provider that knows no code yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            profiles: Mutex::new(BTreeMap::new()),
            failing: false,
        }
    }

    /// A provider that is unreachable.
    #[must_use]
    pub const fn failing() -> Self {
        Self {
            profiles: Mutex::new(BTreeMap::new()),
            failing: true,
        }
    }

    /// Teaches the provider that `code` stands for `profile`.
    pub fn accept(&self, code: &str, profile: ProviderProfile) {
        self.profiles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(code.to_owned(), profile);
    }

    /// Exchanges `code` for its profile; a code works once, as an authorisation code does.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Unavailable`] for a failing provider, [`ProviderError::UnknownCode`] for a
    /// code that was not taught or was exchanged already.
    pub fn exchange(&self, code: &str) -> Result<ProviderProfile, ProviderError> {
        if self.failing {
            return Err(ProviderError::Unavailable);
        }
        self.profiles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(code)
            .ok_or(ProviderError::UnknownCode)
    }
}

impl Default for FakeProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
