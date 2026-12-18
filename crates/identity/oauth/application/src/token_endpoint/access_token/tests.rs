use std::time::Duration;

use oauth_domain::scope::Scope;

use super::*;
use crate::fakes::{Fault, SETTINGS, confidential, fixture, now, working};

#[tokio::test]
async fn a_token_is_stored_and_signed() {
    let fixture = working(vec![]);

    let issued = fixture
        .issuance
        .issue(&confidential(), None, vec![Scope::Email, Scope::Profile])
        .await
        .unwrap();

    let saved = fixture.tokens.saved.lock().unwrap().clone();
    assert_eq!(saved.len(), 1);
    let token = saved.first().unwrap();
    assert_eq!(token.id.as_str().len(), 64);
    assert_eq!(token.client.as_str(), "ClientCredId");
    assert_eq!(token.user_identifier, None);
    assert_eq!(token.scopes, vec![Scope::Email, Scope::Profile]);
    assert_eq!(
        token.expiry,
        now().checked_add(Duration::from_hours(1)).unwrap()
    );
    assert_eq!(issued.expires_in, 3600);
    assert_eq!(
        issued.token,
        format!("signed:ClientCredId:{}:email,profile:3600", token.id)
    );
}

#[tokio::test]
async fn every_token_has_its_own_identifier() {
    let fixture = working(vec![]);

    for _ in 0..2 {
        fixture
            .issuance
            .issue(&confidential(), Some("user@example.com".to_owned()), vec![])
            .await
            .unwrap();
    }

    let saved = fixture.tokens.saved.lock().unwrap().clone();
    assert_ne!(saved.first().unwrap().id, saved[1].id);
    assert_eq!(
        saved.first().unwrap().user_identifier.as_deref(),
        Some("user@example.com")
    );
}

#[tokio::test]
async fn a_token_is_not_stored_when_persistence_is_off() {
    let settings = AccessTokenSettings {
        persist: false,
        ..SETTINGS
    };
    let fixture = fixture(vec![], Fault::None, settings);

    fixture
        .issuance
        .issue(&confidential(), None, vec![])
        .await
        .unwrap();

    assert!(fixture.tokens.saved.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failing_store_is_unavailable() {
    let fixture = fixture(vec![], Fault::Tokens, SETTINGS);

    assert_eq!(
        fixture.issuance.issue(&confidential(), None, vec![]).await,
        Err(TokenError::Unavailable)
    );
}

#[tokio::test]
async fn a_failing_signer_is_unavailable() {
    let fixture = fixture(vec![], Fault::Signer, SETTINGS);

    assert_eq!(
        fixture.issuance.issue(&confidential(), None, vec![]).await,
        Err(TokenError::Signing(SigningFailed))
    );
    assert!(fixture.tokens.saved.lock().unwrap().is_empty());
}

#[test]
fn a_signing_failure_keeps_its_cause_for_the_log() {
    let error = TokenError::Signing(SigningFailed);

    assert_eq!(
        shared_domain::error_chain(&error),
        "the token endpoint could not answer: the access token could not be signed"
    );
}

#[tokio::test]
async fn a_lifetime_beyond_the_calendar_is_unavailable() {
    let settings = AccessTokenSettings {
        lifetime: Duration::MAX,
        persist: true,
    };
    let fixture = fixture(vec![], Fault::None, settings);

    assert_eq!(
        fixture.issuance.issue(&confidential(), None, vec![]).await,
        Err(TokenError::Unavailable)
    );
}

#[test]
fn a_signing_failure_describes_itself() {
    assert_eq!(
        SigningFailed.to_string(),
        "the access token could not be signed"
    );
}
