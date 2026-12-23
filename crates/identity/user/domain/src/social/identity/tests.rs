use std::time::{Duration, SystemTime};

use rstest::rstest;
use shared_domain::{Classified as _, ErrorClass};

use super::{SocialIdentity, SocialIdentityError};
use crate::social::SocialProvider;

#[test]
fn a_new_link_was_last_used_when_it_was_made() {
    let made = SystemTime::UNIX_EPOCH + Duration::from_secs(10);
    let mut identity = SocialIdentity::new(
        "id".to_owned(),
        SocialProvider::Google,
        "sub".to_owned(),
        "user".to_owned(),
        made,
    );
    assert_eq!(identity.last_used_at, made);
    let later = made + Duration::from_secs(5);
    identity.touch_last_used(later);
    assert_eq!(identity.last_used_at, later);
    assert_eq!(identity.created_at, made);
}

#[rstest]
#[case(
    SocialIdentityError::ProviderAlreadyLinked,
    "PROVIDER_ALREADY_LINKED",
    "error.provider-already-linked",
    ErrorClass::Conflict
)]
#[case(
    SocialIdentityError::ProviderAccountAlreadyLinked,
    "PROVIDER_ACCOUNT_ALREADY_LINKED",
    "error.provider-account-already-linked",
    ErrorClass::Conflict
)]
#[case(
    SocialIdentityError::Unlinked,
    "SOCIAL_IDENTITY_UNLINKED",
    "error.social-identity-unlinked",
    ErrorClass::Conflict
)]
#[case(
    SocialIdentityError::NotFound,
    "SOCIAL_IDENTITY_NOT_FOUND",
    "error.social-identity-not-found",
    ErrorClass::NotFound
)]
#[case(
    SocialIdentityError::Unavailable,
    "SOCIAL_IDENTITY_UNAVAILABLE",
    "error.social-identity-unavailable",
    ErrorClass::Transient
)]
fn each_refusal_has_its_php_code_template_and_class(
    #[case] error: SocialIdentityError,
    #[case] code: &str,
    #[case] template: &str,
    #[case] class: ErrorClass,
) {
    assert_eq!(error.code(), code);
    assert_eq!(error.translation_template(), template);
    assert_eq!(error.class(), class);
}

#[test]
fn the_messages_are_the_php_ones() {
    assert_eq!(
        SocialIdentityError::ProviderAlreadyLinked.to_string(),
        "The user already has this provider linked"
    );
    assert_eq!(
        SocialIdentityError::ProviderAccountAlreadyLinked.to_string(),
        "The provider account is already linked to a user"
    );
    assert_eq!(
        SocialIdentityError::NotFound.to_string(),
        "The provider is not linked to the user"
    );
}
