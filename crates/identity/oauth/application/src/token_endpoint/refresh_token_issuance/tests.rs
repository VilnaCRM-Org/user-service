use std::sync::Arc;
use std::time::Duration;

use oauth_domain::scope::Scope;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;

use super::*;
use crate::fakes::{confidential, now};
use crate::fakes_authorization::{FakeRefreshTokens, FakeSealer};

const LIFETIME: Duration = Duration::from_hours(24 * 30);

/// A holder without a user, a scope or a code.
const HOLDER: Holder<'static> = Holder {
    account: None,
    user: None,
    scopes: &[],
    code: None,
};

fn issuance(
    tokens: &Arc<FakeRefreshTokens>,
    sealer: FakeSealer,
    lifetime: Duration,
) -> RefreshTokenIssuance {
    RefreshTokenIssuance::new(
        Arc::<FakeRefreshTokens>::clone(tokens),
        Arc::new(sealer),
        Arc::new(FakeClock::at(now())),
        Arc::new(SequenceUuidGenerator::starting_at(1)),
        lifetime,
    )
}

fn access(stored: bool) -> IssuedAccessToken {
    IssuedAccessToken {
        id: TokenId::parse("access-1").unwrap(),
        stored,
        token: "signed".to_owned(),
        expires_in: 3600,
    }
}

#[tokio::test]
async fn the_token_is_stored_and_its_payload_sealed() {
    let tokens = Arc::new(FakeRefreshTokens::default());

    let sealed = issuance(&tokens, FakeSealer::default(), LIFETIME)
        .issue(
            &confidential(),
            &access(true),
            Holder {
                account: None,
                user: Some("user@example.com"),
                scopes: &[Scope::Email, Scope::Profile],
                code: None,
            },
        )
        .await
        .unwrap();

    let stored = tokens.stored.lock().unwrap().clone();
    let token = stored.first().unwrap();
    assert_eq!(
        token.access_token,
        Some(TokenId::parse("access-1").unwrap())
    );
    assert_eq!(token.expiry, now().checked_add(LIFETIME).unwrap());
    assert_eq!(sealed.id, token.id);
    let payload = sealed.sealed.strip_prefix("oauth-refresh-token~").unwrap();
    let expire_time = LIFETIME.as_secs() + now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    assert_eq!(
        payload,
        format!(
            r#"{{"client_id":"ClientCredId","refresh_token_id":"{}","access_token_id":"access-1","scopes":["email","profile"],"user_id":"user@example.com","expire_time":{expire_time}}}"#,
            token.id
        )
    );
}

#[tokio::test]
async fn an_access_token_that_was_not_stored_is_not_linked() {
    let tokens = Arc::new(FakeRefreshTokens::default());

    issuance(&tokens, FakeSealer::default(), LIFETIME)
        .issue(&confidential(), &access(false), HOLDER)
        .await
        .unwrap();

    let stored = tokens.stored.lock().unwrap().clone();
    assert_eq!(stored.first().unwrap().access_token, None);
}

#[tokio::test]
async fn a_failing_store_is_unavailable() {
    let tokens = Arc::new(FakeRefreshTokens {
        failing: true,
        ..FakeRefreshTokens::default()
    });

    let result = issuance(&tokens, FakeSealer::default(), LIFETIME)
        .issue(&confidential(), &access(true), HOLDER)
        .await;

    assert_eq!(result, Err(TokenError::Unavailable));
}

#[tokio::test]
async fn a_failing_sealer_is_unavailable() {
    let tokens = Arc::new(FakeRefreshTokens::default());

    let result = issuance(&tokens, FakeSealer { failing: true }, LIFETIME)
        .issue(&confidential(), &access(true), HOLDER)
        .await;

    assert_eq!(result, Err(TokenError::Unavailable));
    assert!(tokens.stored.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_lifetime_beyond_the_calendar_is_unavailable() {
    let tokens = Arc::new(FakeRefreshTokens::default());

    let result = issuance(&tokens, FakeSealer::default(), Duration::MAX)
        .issue(&confidential(), &access(true), HOLDER)
        .await;

    assert_eq!(result, Err(TokenError::Unavailable));
}

#[tokio::test]
async fn the_record_names_its_client_and_user_so_a_revocation_finds_it_without_the_access_token() {
    let tokens = Arc::new(FakeRefreshTokens::default());

    issuance(&tokens, FakeSealer::default(), LIFETIME)
        .issue(
            &confidential(),
            &access(false),
            Holder {
                account: None,
                user: Some("user@example.com"),
                ..HOLDER
            },
        )
        .await
        .unwrap();

    let stored = tokens.stored.lock().unwrap().clone();
    let token = stored.first().unwrap();
    assert_eq!(token.client, Some(confidential().id));
    assert_eq!(token.user_identifier.as_deref(), Some("user@example.com"));
}

#[tokio::test]
async fn the_record_keeps_the_code_it_was_issued_from() {
    let tokens = Arc::new(FakeRefreshTokens::default());
    let code = TokenId::parse("code-1").unwrap();

    issuance(&tokens, FakeSealer::default(), LIFETIME)
        .issue(
            &confidential(),
            &access(true),
            Holder {
                account: None,
                code: Some(&code),
                ..HOLDER
            },
        )
        .await
        .unwrap();

    let stored = tokens.stored.lock().unwrap().clone();
    assert_eq!(stored.first().unwrap().authorization_code, Some(code));
}
