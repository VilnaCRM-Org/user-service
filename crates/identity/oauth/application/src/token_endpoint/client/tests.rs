use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use oauth_domain::grant::Grant;
use oauth_domain::scope::Scope;
use oauth_domain::secret::{ClientSecretHash, ClientSecretHasher};

use super::*;
use crate::fakes::{Fault, SETTINGS, fixture, public, restricted, working};

const BASIC_OK: &str = "Basic Q2xpZW50Q3JlZElkOnNlY3JldA==";
const BASIC_WRONG: &str = "Basic Q2xpZW50Q3JlZElkOndyb25n";

fn request(body: &str, authorization: Option<&str>) -> TokenRequest {
    TokenRequest::parse(Some("application/json"), body.as_bytes(), authorization)
}

async fn authenticate(
    clients: Vec<Client>,
    request: &TokenRequest,
    confidential_only: bool,
) -> Result<Client, TokenError> {
    working(clients)
        .authenticator
        .authenticate(request, Grant::ClientCredentials, confidential_only)
        .await
}

fn invalid_client() -> TokenError {
    OAuthError::invalid_client().into()
}

#[tokio::test]
async fn basic_credentials_authenticate() {
    let client = authenticate(
        vec![crate::fakes::confidential()],
        &request("{}", Some(BASIC_OK)),
        true,
    )
    .await
    .unwrap();

    assert_eq!(client.id.as_str(), "ClientCredId");
}

#[tokio::test]
async fn body_credentials_authenticate() {
    let body = r#"{"client_id":"ClientCredId","client_secret":"secret"}"#;

    let client = authenticate(
        vec![crate::fakes::confidential()],
        &request(body, None),
        true,
    )
    .await
    .unwrap();

    assert_eq!(client.id.as_str(), "ClientCredId");
}

fn one_method_only() -> TokenError {
    OAuthError::invalid_request_hint(ONE_AUTHENTICATION_METHOD).into()
}

#[tokio::test]
async fn a_secret_in_the_body_next_to_the_header_is_an_invalid_request() {
    for body in [
        r#"{"client_secret":"secret"}"#,
        r#"{"client_id":"ClientCredId","client_secret":"secret"}"#,
        r#"{"client_id":"invalidId","client_secret":"secret"}"#,
    ] {
        for header in [BASIC_OK, BASIC_WRONG] {
            assert_eq!(
                authenticate(
                    vec![crate::fakes::confidential()],
                    &request(body, Some(header)),
                    true
                )
                .await,
                Err(one_method_only()),
                "{body} {header}"
            );
        }
    }
}

#[tokio::test]
async fn the_same_client_id_may_stand_next_to_the_header() {
    let body = r#"{"client_id":" ClientCredId "}"#;

    let client = authenticate(
        vec![crate::fakes::confidential()],
        &request(body, Some(BASIC_OK)),
        true,
    )
    .await
    .unwrap();

    assert_eq!(client.id.as_str(), "ClientCredId");
}

#[tokio::test]
async fn another_client_id_next_to_the_header_is_an_invalid_request() {
    let body = r#"{"client_id":"PublicId"}"#;

    assert_eq!(
        authenticate(
            vec![crate::fakes::confidential(), public()],
            &request(body, Some(BASIC_OK)),
            false
        )
        .await,
        Err(OAuthError::invalid_request("client_id").into())
    );
}

#[tokio::test]
async fn a_missing_client_id_is_an_invalid_request() {
    assert_eq!(
        authenticate(vec![], &request("{}", None), true).await,
        Err(OAuthError::invalid_request("client_id").into())
    );
}

#[tokio::test]
async fn a_client_id_that_is_no_scalar_is_an_invalid_request() {
    assert_eq!(
        authenticate(vec![], &request(r#"{"client_id":[5]}"#, None), true).await,
        Err(OAuthError::invalid_request("client_id").into())
    );
}

#[tokio::test]
async fn a_client_secret_that_is_no_text_is_an_invalid_request() {
    let body = r#"{"client_id":"ClientCredId","client_secret":{}}"#;

    assert_eq!(
        authenticate(vec![], &request(body, None), true).await,
        Err(OAuthError::invalid_request("client_secret").into())
    );
}

#[tokio::test]
async fn an_unknown_client_is_an_invalid_client() {
    let body = r#"{"client_id":"invalidId","client_secret":"invalidSecret"}"#;

    assert_eq!(
        authenticate(
            vec![crate::fakes::confidential()],
            &request(body, None),
            true
        )
        .await,
        Err(invalid_client())
    );
}

#[tokio::test]
async fn a_client_id_of_no_valid_form_is_an_invalid_client() {
    let body = r#"{"client_id":"a b","client_secret":"secret"}"#;

    assert_eq!(
        authenticate(vec![], &request(body, None), true).await,
        Err(invalid_client())
    );
}

#[tokio::test]
async fn an_inactive_client_is_an_invalid_client() {
    let mut client = crate::fakes::confidential();
    client.active = false;

    assert_eq!(
        authenticate(vec![client], &request("{}", Some(BASIC_OK)), true).await,
        Err(invalid_client())
    );
}

#[tokio::test]
async fn a_wrong_or_missing_secret_is_an_invalid_client() {
    assert_eq!(
        authenticate(
            vec![crate::fakes::confidential()],
            &request("{}", Some(BASIC_WRONG)),
            true
        )
        .await,
        Err(invalid_client())
    );
    for authorization in [Some("Basic Q2xpZW50Q3JlZElk"), None] {
        assert_eq!(
            authenticate(
                vec![crate::fakes::confidential()],
                &request(r#"{"client_id":"ClientCredId"}"#, authorization),
                true
            )
            .await,
            Err(invalid_client()),
            "{authorization:?}"
        );
    }
}

/// Counts the comparisons, so a test can tell that every lookup costs one.
#[derive(Debug, Default)]
struct CountingSecrets(AtomicUsize);

impl ClientSecretHasher for CountingSecrets {
    fn hash(&self, _secret: &str) -> ClientSecretHash {
        ClientSecretHash::from_digest([1; 32])
    }

    fn matches(&self, _candidate: &str, _stored: &ClientSecretHash) -> bool {
        self.0.fetch_add(1, Ordering::SeqCst);
        false
    }
}

#[tokio::test]
async fn an_unknown_client_costs_the_comparison_that_a_known_one_costs() {
    for id in ["ClientCredId", "unknownId", "PublicId"] {
        for secret in ["", "secret"] {
            let hasher = Arc::new(CountingSecrets::default());
            let registry = crate::fakes::FakeClients {
                clients: Mutex::new(vec![crate::fakes::confidential(), public()]),
                failing: false,
            };
            let authenticator = ClientAuthenticator::new(
                Arc::new(registry),
                Arc::<CountingSecrets>::clone(&hasher),
            );
            let body = format!(r#"{{"client_id":"{id}","client_secret":"{secret}"}}"#);

            let _refused = authenticator
                .authenticate(&request(&body, None), Grant::ClientCredentials, true)
                .await;

            assert_eq!(hasher.0.load(Ordering::SeqCst), 1, "{id} {secret:?}");
        }
    }
}

#[tokio::test]
async fn a_public_client_is_refused_where_a_secret_is_required() {
    let body = r#"{"client_id":"PublicId"}"#;

    assert_eq!(
        authenticate(vec![public()], &request(body, None), true).await,
        Err(invalid_client())
    );
}

#[tokio::test]
async fn a_public_client_needs_no_secret_where_none_is_required() {
    let body = r#"{"client_id":"PublicId"}"#;

    let client = authenticate(vec![public()], &request(body, None), false)
        .await
        .unwrap();

    assert_eq!(client.id.as_str(), "PublicId");
}

#[tokio::test]
async fn a_client_without_the_grant_is_an_invalid_client() {
    let client = restricted(Grant::RefreshToken, Scope::Email);

    assert_eq!(
        authenticate(vec![client], &request("{}", Some(BASIC_OK)), true).await,
        Err(invalid_client())
    );
}

#[tokio::test]
async fn the_redirect_uri_is_not_checked_where_the_grant_has_none() {
    let foreign = r#"{"redirect_uri":"https://evil.example.com"}"#;

    assert!(
        authenticate(
            vec![crate::fakes::confidential()],
            &request(foreign, Some(BASIC_OK)),
            true
        )
        .await
        .is_ok()
    );
}

#[tokio::test]
async fn a_confidential_client_with_a_blank_secret_answers_as_an_unknown_client() {
    let mut inactive = crate::fakes::confidential();
    inactive.active = false;

    for (client, id) in [
        (crate::fakes::confidential(), "ClientCredId"),
        (inactive, "ClientCredId"),
        (crate::fakes::confidential(), "unknownId"),
    ] {
        let body = format!(r#"{{"client_id":"{id}","client_secret":"   "}}"#);
        assert_eq!(
            authenticate(vec![client], &request(&body, None), true).await,
            Err(invalid_client()),
            "{id}"
        );
    }
}

#[tokio::test]
async fn a_blank_parameter_counts_as_absent_next_to_the_header() {
    let body = r#"{"client_id":"  ","client_secret":"   "}"#;

    let client = authenticate(
        vec![crate::fakes::confidential()],
        &request(body, Some(BASIC_OK)),
        true,
    )
    .await
    .unwrap();

    assert_eq!(client.id.as_str(), "ClientCredId");
}

#[tokio::test]
async fn body_values_are_trimmed() {
    let body = r#"{"client_id":" ClientCredId ","client_secret":"  secret "}"#;

    let client = authenticate(
        vec![crate::fakes::confidential()],
        &request(body, None),
        true,
    )
    .await
    .unwrap();

    assert_eq!(client.id.as_str(), "ClientCredId");
}

#[tokio::test]
async fn a_failing_registry_is_unavailable() {
    let fixture = fixture(vec![], Fault::Registry, SETTINGS);

    assert_eq!(
        fixture
            .authenticator
            .authenticate(
                &request("{}", Some(BASIC_OK)),
                Grant::ClientCredentials,
                true
            )
            .await,
        Err(TokenError::Unavailable)
    );
}

#[tokio::test]
async fn a_deactivated_public_client_is_refused_although_league_lets_it_through() {
    let body = r#"{"client_id":"PublicId"}"#;
    let mut inactive = public();
    inactive.active = false;

    assert_eq!(
        authenticate(vec![inactive], &request(body, None), false).await,
        Err(invalid_client())
    );
}

#[tokio::test]
async fn a_public_client_restricted_to_other_grants_is_refused() {
    let body = r#"{"client_id":"PublicId"}"#;
    let restricted = public().with_grants(vec![Grant::RefreshToken]);

    assert_eq!(
        authenticate(vec![restricted], &request(body, None), false).await,
        Err(invalid_client())
    );
}

#[tokio::test]
async fn a_client_without_any_grant_is_refused_for_every_grant() {
    let public = public().with_grants(Vec::new());
    let confidential = crate::fakes::confidential().with_grants(Vec::new());
    let public_body = request(r#"{"client_id":"PublicId"}"#, None);
    let confidential_body = request("{}", Some(BASIC_OK));
    let rig = working(vec![public, confidential]);

    for grant in Grant::ALL {
        for body in [&public_body, &confidential_body] {
            let found = rig.authenticator.authenticate(body, grant, false).await;

            assert_eq!(found, Err(invalid_client()), "{grant:?}");
        }
    }
}

#[tokio::test]
async fn an_active_public_client_with_the_grant_is_authenticated() {
    let body = r#"{"client_id":"PublicId"}"#;
    let client = public().with_grants(vec![Grant::ClientCredentials]);

    let found = authenticate(vec![client], &request(body, None), false)
        .await
        .unwrap();

    assert_eq!(found.id.as_str(), "PublicId");
}

#[tokio::test]
async fn a_confidential_client_is_checked_for_activity_and_grant() {
    let mut inactive = crate::fakes::confidential();
    inactive.active = false;

    assert_eq!(
        authenticate(vec![inactive], &request("{}", Some(BASIC_OK)), false).await,
        Err(invalid_client())
    );
}
