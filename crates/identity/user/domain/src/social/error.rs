//! Why a social flow stopped.

use std::time::Duration;

use shared_domain::{Classified, ErrorClass};

/// A refusal or a failure of a social flow.
///
/// Every variant has the stable `error_code`, the static `detail` and the status of the PHP
/// problem document. The detail never carries what a provider said: a provider message may embed
/// request URLs with the client id, internal host names or status lines (CWE-209), so the cause is
/// logged by the adapter and never returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SocialFlowError {
    /// The provider of the URL is not one of the four.
    #[error("unsupported OAuth provider")]
    UnsupportedProvider,
    /// The callback lacks the code, the state or the flow-binding cookie.
    #[error("missing required OAuth parameters: code, state, or flow-binding cookie")]
    MissingParameters,
    /// The state was issued for another provider.
    #[error("the provider does not match the provider of the state")]
    ProviderMismatch,
    /// The state is unknown, was consumed already or does not belong to this browser.
    #[error("invalid or already consumed OAuth state")]
    InvalidState,
    /// The state has expired.
    #[error("the OAuth state has expired")]
    StateExpired,
    /// The provider returned no e-mail address.
    #[error("the provider did not return an email address")]
    EmailUnavailable,
    /// The provider did not return a verified e-mail address.
    #[error("the provider did not return a verified email address")]
    UnverifiedProviderEmail,
    /// The provider is slow, unreachable or answered with something unusable.
    #[error("the provider is unavailable")]
    ProviderUnavailable,
    /// The store of the flow state is unreachable; the flow fails closed.
    #[error("the store of the OAuth state is unavailable; retry after {retry_after:?}")]
    StateStoreUnavailable {
        /// The `Retry-After` hint of the key-value store.
        retry_after: Duration,
    },
}

impl SocialFlowError {
    /// The `error_code` member of the problem document.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedProvider => "unsupported_provider",
            Self::MissingParameters => "missing_oauth_parameters",
            Self::ProviderMismatch => "provider_mismatch",
            Self::InvalidState => "invalid_state",
            Self::StateExpired => "state_expired",
            Self::EmailUnavailable => "provider_email_unavailable",
            Self::UnverifiedProviderEmail => "unverified_provider_email",
            Self::ProviderUnavailable => "provider_unavailable",
            Self::StateStoreUnavailable { .. } => "state_store_unavailable",
        }
    }

    /// The static `detail` member of the problem document.
    #[must_use]
    pub const fn detail(&self) -> &'static str {
        match self {
            Self::UnsupportedProvider => "The requested authentication provider is not supported.",
            Self::MissingParameters => "The authentication request is missing required parameters.",
            Self::ProviderMismatch => {
                "The authentication provider does not match the original request."
            }
            Self::InvalidState => "The authentication request could not be verified.",
            Self::StateExpired => "The authentication request has expired. Please try again.",
            Self::EmailUnavailable => {
                "The authentication provider did not return an email address."
            }
            Self::UnverifiedProviderEmail => {
                "The authentication provider did not return a verified email address."
            }
            Self::ProviderUnavailable => {
                "The authentication provider is currently unavailable. Try again later."
            }
            Self::StateStoreUnavailable { .. } => {
                "The authentication service is temporarily unavailable. Try again later."
            }
        }
    }

    /// The HTTP status of the problem document.
    #[must_use]
    pub const fn status(&self) -> u16 {
        match self {
            Self::UnsupportedProvider | Self::MissingParameters | Self::ProviderMismatch => 400,
            Self::InvalidState
            | Self::StateExpired
            | Self::EmailUnavailable
            | Self::UnverifiedProviderEmail => 422,
            Self::ProviderUnavailable | Self::StateStoreUnavailable { .. } => 503,
        }
    }
}

impl Classified for SocialFlowError {
    fn class(&self) -> ErrorClass {
        match self {
            Self::UnsupportedProvider
            | Self::MissingParameters
            | Self::ProviderMismatch
            | Self::InvalidState
            | Self::StateExpired
            | Self::EmailUnavailable
            | Self::UnverifiedProviderEmail => ErrorClass::Validation,
            Self::ProviderUnavailable | Self::StateStoreUnavailable { .. } => ErrorClass::Transient,
        }
    }
}

#[cfg(test)]
mod tests;
