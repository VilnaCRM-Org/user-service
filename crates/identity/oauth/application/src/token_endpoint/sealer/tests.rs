use super::*;

#[test]
fn every_purpose_has_its_own_label() {
    assert_eq!(
        Purpose::AuthorizationCode.label(),
        "oauth-authorization-code"
    );
    assert_eq!(Purpose::RefreshToken.label(), "oauth-refresh-token");
}

#[test]
fn the_failures_describe_themselves() {
    assert_eq!(SealFailed.to_string(), "the payload could not be sealed");
    assert_eq!(OpenFailed.to_string(), "the sealed text cannot be opened");
}
