use std::sync::Mutex;

use oauth_domain::code::AuthorizationCode;
use oauth_domain::token::{AccessToken, RefreshToken, TokenId};

use super::*;

/// Records what was asked, and fails when told to.
#[derive(Debug, Default)]
struct Recorder {
    calls: Mutex<Vec<String>>,
    failing: bool,
}

impl Recorder {
    fn record(&self, call: &str, cleared: u64) -> Result<u64, OAuthStoreError> {
        self.remember(call);
        if self.failing {
            Err(OAuthStoreError)
        } else {
            Ok(cleared)
        }
    }

    fn remember(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_owned());
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl CredentialsRevoker for Recorder {
    async fn revoke_for_user(&self, user_identifier: &str) -> Result<(), OAuthStoreError> {
        self.record(&format!("user {user_identifier}"), 0).map(drop)
    }

    async fn revoke_for_client(&self, client: &ClientId) -> Result<(), OAuthStoreError> {
        self.record(&format!("client {client}"), 0).map(drop)
    }

    async fn revoke_for_user_and_client(
        &self,
        user_identifier: &str,
        client: &ClientId,
    ) -> Result<(), OAuthStoreError> {
        self.record(&format!("user {user_identifier} at client {client}"), 0)
            .map(drop)
    }

    async fn family_generation(
        &self,
        _user_identifier: &str,
        _client: &ClientId,
    ) -> Result<i64, OAuthStoreError> {
        Ok(0)
    }

    async fn revoke_for_authorization_code(&self, code: &TokenId) -> Result<(), OAuthStoreError> {
        self.record(&format!("code {code}"), 0).map(drop)
    }

    async fn authorization_code_replayed(&self, _code: &TokenId) -> Result<bool, OAuthStoreError> {
        Ok(false)
    }
}

#[async_trait::async_trait]
impl AccessTokenRepository for Recorder {
    async fn find(&self, _id: &TokenId) -> Result<Option<AccessToken>, OAuthStoreError> {
        Ok(None)
    }

    async fn save(&self, _token: &AccessToken) -> Result<(), OAuthStoreError> {
        Ok(())
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        self.record("access", 3)
    }
}

#[async_trait::async_trait]
impl RefreshTokenRepository for Recorder {
    async fn find(&self, _id: &TokenId) -> Result<Option<RefreshToken>, OAuthStoreError> {
        Ok(None)
    }

    async fn save(&self, _token: &RefreshToken) -> Result<(), OAuthStoreError> {
        Ok(())
    }

    async fn revoke(&self, _id: &TokenId) -> Result<bool, OAuthStoreError> {
        Ok(false)
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        self.record("refresh", 2)
    }
}

#[async_trait::async_trait]
impl AuthorizationCodeRepository for Recorder {
    async fn find(&self, _id: &TokenId) -> Result<Option<AuthorizationCode>, OAuthStoreError> {
        Ok(None)
    }

    async fn save(&self, _code: &AuthorizationCode) -> Result<(), OAuthStoreError> {
        Ok(())
    }

    async fn revoke(&self, _id: &TokenId) -> Result<bool, OAuthStoreError> {
        Ok(false)
    }

    async fn clear_expired(&self) -> Result<u64, OAuthStoreError> {
        self.record("codes", 1)
    }
}

fn clearing(failing: bool) -> (Arc<Recorder>, ClearExpired) {
    let recorder = Arc::new(Recorder {
        failing,
        ..Recorder::default()
    });
    let clear = ClearExpired::new(
        Arc::<Recorder>::clone(&recorder),
        Arc::<Recorder>::clone(&recorder),
        Arc::<Recorder>::clone(&recorder),
    );
    (recorder, clear)
}

#[tokio::test]
async fn a_user_is_revoked_by_the_identifier_of_the_user() {
    let recorder = Arc::new(Recorder::default());
    let revoke = RevokeCredentials::new(Arc::<Recorder>::clone(&recorder));

    revoke.for_user("ann@example.com").await.unwrap();

    assert_eq!(recorder.calls(), ["user ann@example.com"]);
}

#[tokio::test]
async fn a_client_is_revoked_by_its_identifier() {
    let recorder = Arc::new(Recorder::default());
    let revoke = RevokeCredentials::new(Arc::<Recorder>::clone(&recorder));

    revoke
        .for_client(&ClientId::parse("alpha").unwrap())
        .await
        .unwrap();

    assert_eq!(recorder.calls(), ["client alpha"]);
}

#[tokio::test]
async fn a_failing_store_fails_the_revocation() {
    let recorder = Arc::new(Recorder {
        failing: true,
        ..Recorder::default()
    });
    let revoke = RevokeCredentials::new(recorder);

    assert_eq!(
        revoke.for_user("ann@example.com").await,
        Err(OAuthStoreError)
    );
    assert_eq!(
        revoke.for_client(&ClientId::parse("alpha").unwrap()).await,
        Err(OAuthStoreError)
    );
}

#[tokio::test]
async fn no_selection_clears_every_kind_in_order() {
    let (recorder, clear) = clearing(false);

    let cleared = clear.run(Selection::default()).await.unwrap();

    assert_eq!(
        cleared,
        Cleared {
            access_tokens: 3,
            refresh_tokens: 2,
            authorization_codes: 1
        }
    );
    assert_eq!(recorder.calls(), ["access", "refresh", "codes"]);
}

#[tokio::test]
async fn a_selection_clears_only_the_kinds_it_names() {
    let selections = [
        (
            Selection {
                access_tokens: true,
                ..Selection::default()
            },
            vec!["access"],
        ),
        (
            Selection {
                refresh_tokens: true,
                ..Selection::default()
            },
            vec!["refresh"],
        ),
        (
            Selection {
                authorization_codes: true,
                ..Selection::default()
            },
            vec!["codes"],
        ),
        (
            Selection {
                access_tokens: true,
                authorization_codes: true,
                ..Selection::default()
            },
            vec!["access", "codes"],
        ),
    ];

    for (selection, expected) in selections {
        let (recorder, clear) = clearing(false);

        clear.run(selection).await.unwrap();

        assert_eq!(recorder.calls(), expected);
    }
}

#[tokio::test]
async fn a_failing_store_stops_the_clearing() {
    let (recorder, clear) = clearing(true);

    assert_eq!(clear.run(Selection::default()).await, Err(OAuthStoreError));
    assert_eq!(recorder.calls(), ["access"]);
}

#[tokio::test]
async fn a_failure_of_a_later_kind_is_reported() {
    for selection in [
        Selection {
            refresh_tokens: true,
            ..Selection::default()
        },
        Selection {
            authorization_codes: true,
            ..Selection::default()
        },
    ] {
        let (_recorder, clear) = clearing(true);

        assert_eq!(clear.run(selection).await, Err(OAuthStoreError));
    }
}
