use super::*;

#[test]
fn no_token_is_accepted() {
    assert_eq!(
        UnavailableVerifier.verify("a.b.c"),
        Err(AccessTokenRejection::Invalid)
    );
}

#[test]
fn no_token_is_issued() {
    assert_eq!(UnavailableIssuer.issue("user", "session"), Err(IssueFailed));
}

#[test]
fn no_service_token_is_issued() {
    assert_eq!(
        UnavailableIssuer.issue_service("client", "token", &["email"], Duration::from_hours(1)),
        Err(IssueFailed)
    );
}
