use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_TYPE, LOCATION, REFERRER_POLICY, WWW_AUTHENTICATE,
};
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::Value;
use tower::ServiceExt as _;

use super::*;
use crate::authorize_endpoint::AuthorizeEndpoint;
use crate::authorize_endpoint::consent::{AuthorizationConsent, DeniedConsent, ImplicitConsent};
use crate::fakes::confidential;
use crate::fakes_authorization::{CODE_TTL, Faults, parameter, server};
use crate::http::router;

const PATH: &str = "/oauth/authorize?response_type=code&client_id=ClientCredId&redirect_uri=https%3A%2F%2Fexample.com";

#[derive(Debug)]
struct FakeOwners(Result<ResourceOwner, OwnerError>);

#[async_trait::async_trait]
impl ResourceOwners for FakeOwners {
    async fn resolve(&self, _extensions: &Extensions) -> Result<ResourceOwner, OwnerError> {
        self.0.clone()
    }
}

fn signed_in() -> ResourceOwner {
    ResourceOwner::new("owner@example.com".to_owned())
}

fn app(
    owner: Result<ResourceOwner, OwnerError>,
    consent: Arc<dyn AuthorizationConsent>,
    faults: Faults,
) -> Router {
    let server = server(vec![confidential()], consent, faults);
    let state = OAuthState {
        authorize_endpoint: Some(Arc::new(AuthorizeEndpoint::new(server.ports, CODE_TTL))),
        resource_owners: Some(Arc::new(FakeOwners(owner))),
        ..OAuthState::default()
    };
    router::<OAuthState>().split_for_parts().0.with_state(state)
}

fn working_app() -> Router {
    app(
        Ok(signed_in()),
        Arc::new(ImplicitConsent),
        Faults::default(),
    )
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }

    fn location(&self) -> &str {
        self.headers.get(LOCATION).unwrap().to_str().unwrap()
    }
}

async fn get(app: Router, path: &str, authorization: Option<&str>) -> Answer {
    let mut request = Request::get(path);
    if let Some(authorization) = authorization {
        request = request.header(AUTHORIZATION, authorization);
    }
    let response = app
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap(),
    }
}

#[tokio::test]
async fn a_signed_in_owner_is_redirected_with_a_code() {
    let answer = get(working_app(), &format!("{PATH}&state=xyz"), None).await;

    assert_eq!(answer.status, StatusCode::FOUND);
    assert!(answer.location().starts_with("https://example.com?code="));
    assert_eq!(
        parameter(answer.location(), "state").as_deref(),
        Some("xyz")
    );
    assert_eq!(answer.body, "");
}

#[tokio::test]
async fn the_redirect_with_the_code_is_neither_cached_nor_leaked_through_the_referrer() {
    let answer = get(working_app(), PATH, None).await;

    assert_eq!(answer.status, StatusCode::FOUND);
    assert_eq!(answer.headers[CACHE_CONTROL], "no-store");
    assert_eq!(answer.headers[REFERRER_POLICY], "no-referrer");
}

#[tokio::test]
async fn a_caller_that_is_not_signed_in_gets_the_401_document() {
    let app = app(
        Err(OwnerError::Unauthenticated("Authentication required.")),
        Arc::new(ImplicitConsent),
        Faults::default(),
    );

    let answer = get(app, PATH, None).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(answer.headers.get(WWW_AUTHENTICATE).unwrap(), "Bearer");
    assert_eq!(answer.json()["detail"], "Authentication required.");
    assert_eq!(answer.json()["title"], "Unauthorized");
}

#[tokio::test]
async fn an_owner_that_cannot_be_resolved_is_a_server_failure() {
    let app = app(
        Err(OwnerError::Unavailable),
        Arc::new(ImplicitConsent),
        Faults::default(),
    );

    let answer = get(app, PATH, None).await;

    assert_eq!(answer.status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn without_a_database_the_endpoint_is_unavailable() {
    let app = router::<OAuthState>()
        .split_for_parts()
        .0
        .with_state(OAuthState::default());

    let answer = get(app, PATH, None).await;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_failing_store_is_a_server_failure() {
    let app = app(
        Ok(signed_in()),
        Arc::new(ImplicitConsent),
        Faults {
            registry: true,
            ..Faults::default()
        },
    );

    let answer = get(app, PATH, None).await;

    assert_eq!(answer.status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn an_unknown_client_is_the_json_error_of_league() {
    let answer = get(
        working_app(),
        "/oauth/authorize?response_type=code&client_id=InvalidClientId&redirect_uri=https%3A%2F%2Fexample.com",
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        answer.headers.get(CONTENT_TYPE).unwrap(),
        "application/json"
    );
    assert_eq!(answer.headers.get(WWW_AUTHENTICATE), None);
    assert_eq!(
        answer.json(),
        serde_json::json!({
            "error": "invalid_client",
            "error_description": "Client authentication failed",
        })
    );
}

#[tokio::test]
async fn a_bearer_header_names_its_scheme_in_the_challenge() {
    let answer = get(
        working_app(),
        "/oauth/authorize?response_type=code&client_id=InvalidClientId",
        Some("Bearer token"),
    )
    .await;

    assert_eq!(
        answer.headers.get(WWW_AUTHENTICATE).unwrap(),
        "Bearer realm=\"OAuth\""
    );
}

#[tokio::test]
async fn another_response_type_is_an_unsupported_grant_type() {
    let answer = get(
        working_app(),
        "/oauth/authorize?response_type=token&client_id=ClientCredId",
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.json()["error"], "unsupported_grant_type");
    assert_eq!(
        answer.json()["hint"],
        "Check that all required parameters have been provided"
    );
}

#[tokio::test]
async fn an_unknown_scope_is_redirected_to_the_client() {
    let answer = get(working_app(), &format!("{PATH}&scope=unknown_scope"), None).await;

    assert_eq!(answer.status, StatusCode::FOUND);
    assert_eq!(
        answer.location(),
        "https://example.com?&error=invalid_scope&error_description=The+requested+scope+is+invalid%2C+unknown%2C+or+malformed&hint=Check+the+%60unknown_scope%60+scope"
    );
}

#[tokio::test]
async fn a_denied_request_is_redirected_with_access_denied() {
    let app = app(Ok(signed_in()), Arc::new(DeniedConsent), Faults::default());

    let answer = get(app, &format!("{PATH}&state=s"), None).await;

    assert_eq!(answer.status, StatusCode::FOUND);
    assert_eq!(
        answer.location(),
        "https://example.com?state=s&error=access_denied&error_description=The+resource+owner+or+authorization+server+denied+the+request.&hint=The+user+denied+the+request"
    );
}

#[test]
fn a_location_that_is_no_header_value_is_a_server_failure() {
    assert_eq!(
        redirect("https://example.com/\n").status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
}
