//! The consent of a visitor to the privacy text, given at the sign-up.

use std::time::SystemTime;

/// Which version of the privacy text the visitor accepted, and when.
///
/// The version is one that the service is configured to know, and the moment is the clock of the
/// service: neither the clock, the address nor the browser of the visitor is kept.
#[derive(Clone, PartialEq, Eq)]
pub struct PrivacyConsent {
    /// The version of the text.
    pub version: String,
    /// When the service recorded it.
    pub accepted_at: SystemTime,
}

impl std::fmt::Debug for PrivacyConsent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrivacyConsent").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests;
