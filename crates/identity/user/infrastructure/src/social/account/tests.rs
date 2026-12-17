use serde_json::{Value, json};
use user_domain::social::{SocialFlowError, SocialProfile, SocialProvider};

use super::{facebook_profile, github_profile, google_profile, provider_id, twitter_profile};

fn profile(id: &str, email: &str, name: &str, verified: bool) -> SocialProfile {
    SocialProfile {
        provider_id: id.to_owned(),
        email: email.to_owned(),
        name: name.to_owned(),
        email_verified: verified,
    }
}

#[test]
fn google_trusts_only_a_boolean_true() {
    let owner =
        json!({"sub": "117", "email": "ada@example.com", "email_verified": true, "name": "Ada"});
    assert_eq!(
        google_profile(&owner),
        Ok(profile("117", "ada@example.com", "Ada", true))
    );
}

#[test]
fn google_refuses_an_address_that_is_not_verified() {
    let cases = [
        json!({"sub": "1", "email": "a@b.c", "email_verified": false}),
        json!({"sub": "1", "email": "a@b.c", "email_verified": "true"}),
        json!({"sub": "1", "email": "a@b.c"}),
        json!({"sub": "1", "email_verified": true}),
    ];
    for owner in cases {
        assert_eq!(
            google_profile(&owner),
            Err(SocialFlowError::UnverifiedProviderEmail),
            "{owner}"
        );
    }
}

#[test]
fn google_without_a_name_has_an_empty_one() {
    let owner = json!({"sub": "9", "email": "a@b.c", "email_verified": true});
    assert_eq!(google_profile(&owner).unwrap().name, "");
}

#[test]
fn github_takes_the_primary_verified_address_and_the_name() {
    let owner = json!({"id": 583_231, "login": "octocat", "name": "The Octocat"});
    let emails = json!([
        {"email": "other@example.com", "primary": false, "verified": true},
        {"email": "unverified@example.com", "primary": true, "verified": false},
        {"email": "octo@example.com", "primary": true, "verified": true},
    ]);
    assert_eq!(
        github_profile(&owner, &emails),
        Ok(profile("583231", "octo@example.com", "The Octocat", true))
    );
}

#[test]
fn github_falls_back_to_the_login_and_then_to_nothing() {
    let emails = json!([{"email": "o@example.com", "primary": true, "verified": true}]);
    assert_eq!(
        github_profile(&json!({"id": "7", "login": "octo", "name": null}), &emails)
            .unwrap()
            .name,
        "octo"
    );
    assert_eq!(github_profile(&json!({"id": 7}), &emails).unwrap().name, "");
}

#[test]
fn github_without_a_primary_verified_address_is_unverified() {
    let owner = json!({"id": 1});
    for emails in [
        json!([]),
        json!([{"email": "a@b.c", "primary": true, "verified": false}]),
        json!([{"email": "a@b.c", "primary": false, "verified": true}]),
        json!([{"primary": true, "verified": true}]),
        json!({"message": "not a list"}),
    ] {
        assert_eq!(
            github_profile(&owner, &emails),
            Err(SocialFlowError::UnverifiedProviderEmail),
            "{emails}"
        );
    }
}

#[test]
fn facebook_returns_the_address_marked_unverified() {
    let owner = json!({"id": "1234", "name": "Mark", "email": "m@example.com"});
    assert_eq!(
        facebook_profile(&owner),
        Ok(profile("1234", "m@example.com", "Mark", false))
    );
}

#[test]
fn facebook_without_an_address_has_none() {
    assert_eq!(
        facebook_profile(&json!({"id": "1", "name": "M"})),
        Err(SocialFlowError::EmailUnavailable)
    );
}

#[test]
fn twitter_reads_the_wrapped_document() {
    let owner = json!({"data": {"id": "2244994945", "name": "X Dev", "username": "xdev", "confirmed_email": "x@example.com"}});
    assert_eq!(
        twitter_profile(&owner),
        Ok(profile("2244994945", "x@example.com", "X Dev", false))
    );
}

#[test]
fn twitter_falls_back_to_the_username_and_needs_an_address() {
    let owner =
        json!({"data": {"id": "1", "username": "xdev", "confirmed_email": "x@example.com"}});
    assert_eq!(twitter_profile(&owner).unwrap().name, "xdev");
    let no_name = json!({"data": {"id": "1", "confirmed_email": "x@example.com"}});
    assert_eq!(twitter_profile(&no_name).unwrap().name, "");
    assert_eq!(
        twitter_profile(&json!({"data": {"id": "1", "name": "X"}})),
        Err(SocialFlowError::EmailUnavailable)
    );
}

#[test]
fn twitter_needs_the_identifier_inside_data() {
    assert_eq!(
        twitter_profile(&json!({"id": "1", "confirmed_email": "x@example.com"})),
        Err(SocialFlowError::ProviderUnavailable)
    );
}

#[test]
fn the_identifier_is_read_from_each_providers_field() {
    assert_eq!(
        provider_id(SocialProvider::Google, &json!({"sub": "s"})).unwrap(),
        "s"
    );
    assert_eq!(
        provider_id(SocialProvider::Github, &json!({"id": 5})).unwrap(),
        "5"
    );
    assert_eq!(
        provider_id(SocialProvider::Github, &json!({"id": u64::MAX})).unwrap(),
        u64::MAX.to_string()
    );
    assert_eq!(
        provider_id(SocialProvider::Facebook, &json!({"id": "f"})).unwrap(),
        "f"
    );
    assert_eq!(
        provider_id(SocialProvider::Twitter, &json!({"data": {"id": "t"}})).unwrap(),
        "t"
    );
}

#[test]
fn a_missing_or_malformed_identifier_is_unusable() {
    for owner in [
        json!({}),
        json!({"id": null}),
        json!({"id": 1.5}),
        json!({"id": true}),
        Value::Null,
    ] {
        assert_eq!(
            provider_id(SocialProvider::Github, &owner),
            Err(SocialFlowError::ProviderUnavailable),
            "{owner}"
        );
    }
}
