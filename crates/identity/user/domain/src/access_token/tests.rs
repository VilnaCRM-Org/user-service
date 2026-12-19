use rstest::rstest;

use super::*;

#[rstest]
#[case(AccessTokenRejection::Invalid, MESSAGE_INVALID_TOKEN)]
#[case(AccessTokenRejection::InvalidClaims, MESSAGE_INVALID_CLAIMS)]
fn a_rejection_displays_the_php_message(
    #[case] rejection: AccessTokenRejection,
    #[case] message: &str,
) {
    assert_eq!(rejection.to_string(), message);
}

#[test]
fn a_failed_signature_displays_a_fixed_text() {
    assert_eq!(
        IssueFailed.to_string(),
        "the access token could not be signed"
    );
}
