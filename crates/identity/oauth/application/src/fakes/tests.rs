use oauth_domain::repository::{
    AccessTokenRepository as _, AuthorizationCodeRepository as _, ClientFilter,
    ClientRepository as _, CredentialsRevoker as _, RefreshTokenRepository as _,
};
use oauth_domain::secret::ClientSecretHasher as _;
use oauth_domain::token::TokenId;

use super::{DIGEST_OF_SECRET, FakeClients, FakeHasher, FakeTokens, client_id, confidential};
use crate::fakes_authorization::{FakeCodes, FakeRefreshTokens, parameter, working_server};

#[test]
fn the_fake_hasher_knows_one_secret() {
    let hash = FakeHasher.hash("anything");

    assert_eq!(hash.as_str(), DIGEST_OF_SECRET);
    assert!(FakeHasher.matches("secret", &hash));
    assert!(!FakeHasher.matches("other", &hash));
}

#[tokio::test]
async fn the_fake_registry_and_tokens_keep_nothing_but_what_the_tests_give() {
    let clients = FakeClients::default();
    let tokens = FakeTokens::default();

    clients.save(&confidential()).await.unwrap();
    clients.remove(&client_id("ClientCredId")).await.unwrap();

    assert_eq!(clients.list(&ClientFilter::default()).await.unwrap(), []);
    assert_eq!(
        tokens.find(&TokenId::parse("ab").unwrap()).await.unwrap(),
        None
    );
    assert_eq!(tokens.clear_expired().await.unwrap(), 0);
}

#[tokio::test]
async fn the_fake_code_and_refresh_token_stores_have_nothing_to_clear() {
    assert_eq!(FakeCodes::default().clear_expired().await.unwrap(), 0);
    assert_eq!(
        FakeRefreshTokens::default().clear_expired().await.unwrap(),
        0
    );
}

#[test]
fn a_parameter_is_read_from_the_query_or_else_from_the_fragment() {
    assert_eq!(parameter("https://a/b?x=1", "x").as_deref(), Some("1"));
    assert_eq!(parameter("https://a/b#x=2", "x").as_deref(), Some("2"));
    assert_eq!(parameter("https://a/b", "x"), None);
}

#[tokio::test]
async fn the_fake_revoker_revokes_nothing_by_user_or_client_and_keeps_generation_zero() {
    let server = working_server(vec![confidential()]);
    let client = client_id("ClientCredId");

    assert!(
        server
            .credentials
            .revoke_for_user("user@example.com")
            .await
            .is_err()
    );
    assert!(server.credentials.revoke_for_client(&client).await.is_err());
    assert!(
        server
            .credentials
            .revoke_for_user_and_client("user@example.com", &client)
            .await
            .is_err()
    );
    assert_eq!(
        server
            .credentials
            .family_generation("user@example.com", &client)
            .await
            .unwrap(),
        0
    );
}
