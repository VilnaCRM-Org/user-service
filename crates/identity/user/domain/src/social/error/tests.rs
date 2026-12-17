use std::time::Duration;

use rstest::rstest;
use shared_domain::{Classified as _, ErrorClass};

use super::SocialFlowError;

const DOWN: SocialFlowError = SocialFlowError::StateStoreUnavailable {
    retry_after: Duration::from_secs(1),
};

#[rstest]
#[case(
    SocialFlowError::UnsupportedProvider,
    "unsupported_provider",
    400,
    "The requested authentication provider is not supported."
)]
#[case(
    SocialFlowError::MissingParameters,
    "missing_oauth_parameters",
    400,
    "The authentication request is missing required parameters."
)]
#[case(
    SocialFlowError::ProviderMismatch,
    "provider_mismatch",
    400,
    "The authentication provider does not match the original request."
)]
#[case(
    SocialFlowError::InvalidState,
    "invalid_state",
    422,
    "The authentication request could not be verified."
)]
#[case(
    SocialFlowError::StateExpired,
    "state_expired",
    422,
    "The authentication request has expired. Please try again."
)]
#[case(
    SocialFlowError::EmailUnavailable,
    "provider_email_unavailable",
    422,
    "The authentication provider did not return an email address."
)]
#[case(
    SocialFlowError::UnverifiedProviderEmail,
    "unverified_provider_email",
    422,
    "The authentication provider did not return a verified email address."
)]
#[case(
    SocialFlowError::ProviderUnavailable,
    "provider_unavailable",
    503,
    "The authentication provider is currently unavailable. Try again later."
)]
#[case(
    DOWN,
    "state_store_unavailable",
    503,
    "The authentication service is temporarily unavailable. Try again later."
)]
fn each_error_has_the_php_code_status_and_static_detail(
    #[case] error: SocialFlowError,
    #[case] code: &str,
    #[case] status: u16,
    #[case] detail: &str,
) {
    assert_eq!(error.code(), code);
    assert_eq!(error.status(), status);
    assert_eq!(error.detail(), detail);
}

#[rstest]
#[case(SocialFlowError::UnsupportedProvider, ErrorClass::Validation)]
#[case(SocialFlowError::InvalidState, ErrorClass::Validation)]
#[case(SocialFlowError::UnverifiedProviderEmail, ErrorClass::Validation)]
#[case(SocialFlowError::ProviderUnavailable, ErrorClass::Transient)]
#[case(DOWN, ErrorClass::Transient)]
fn the_class_follows_the_status(#[case] error: SocialFlowError, #[case] class: ErrorClass) {
    assert_eq!(error.class(), class);
}

#[test]
fn the_messages_name_the_failure_without_provider_text() {
    assert_eq!(
        SocialFlowError::InvalidState.to_string(),
        "invalid or already consumed OAuth state"
    );
    assert!(DOWN.to_string().contains("retry after"));
}
