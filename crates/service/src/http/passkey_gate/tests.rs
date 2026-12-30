use axum::Router;
use axum::body::Body;
use axum::http::{HeaderValue, Method, Request, StatusCode, header};
use axum::middleware::from_fn_with_state;
use axum::routing::{any, post};
use http_body_util::BodyExt as _;
use rstest::rstest;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::{
    MONITORING_NOT_READY, PROBLEM_TYPE, PasskeyGate, Readiness, TRAFFIC_DISABLED, gate_passkeys,
};

const OPEN: PasskeyGate = PasskeyGate {
    production: true,
    readiness: Readiness {
        traffic_enabled: true,
        monitoring_ready: true,
    },
    max_body: 4096,
};
const TRAFFIC_OFF: PasskeyGate = PasskeyGate {
    readiness: Readiness {
        traffic_enabled: false,
        monitoring_ready: true,
    },
    ..OPEN
};
const MONITORING_OFF: PasskeyGate = PasskeyGate {
    readiness: Readiness {
        traffic_enabled: true,
        monitoring_ready: false,
    },
    ..OPEN
};

async fn reached() -> &'static str {
    "reached"
}

fn app(gate: PasskeyGate) -> Router {
    Router::new()
        .route("/api/passkeys/{kind}/{step}", post(reached))
        .route("/api/users", post(reached))
        .route("/api/graphql", any(reached))
        .layer(from_fn_with_state(gate, gate_passkeys))
}

async fn send(gate: PasskeyGate, request: Request<Body>) -> (StatusCode, String, Option<String>) {
    let response = app(gate).oneshot(request).await.unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|value| value.to_str().unwrap().to_owned());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        String::from_utf8(body.to_vec()).unwrap(),
        content_type,
    )
}

fn post_to(path: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(path)
        .body(Body::empty())
        .unwrap()
}

fn graphql(query: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/api/graphql")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "query": query }).to_string()))
        .unwrap()
}

#[rstest]
#[case("/api/passkeys/signup/options")]
#[case("/api/passkeys/signup/complete")]
#[case("/api/passkeys/register/options")]
#[case("/api/passkeys/register/complete")]
#[case("/api/passkeys/signin/options")]
#[case("/api/passkeys/signin/complete")]
#[tokio::test]
async fn every_passkey_path_is_unavailable_in_production_while_traffic_is_off(#[case] path: &str) {
    let (status, body, content_type) = send(TRAFFIC_OFF, post_to(path)).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    let document: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        document,
        json!({
            "type": "/errors/passkey-production-readiness",
            "title": "Service Unavailable",
            "status": 503,
            "detail": TRAFFIC_DISABLED,
        })
    );
}

#[tokio::test]
async fn a_passkey_path_answers_the_monitoring_detail_once_traffic_is_on() {
    let (status, body, _type) = send(MONITORING_OFF, post_to("/api/passkeys/signin/options")).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let document: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(document["type"], PROBLEM_TYPE);
    assert_eq!(document["detail"], MONITORING_NOT_READY);
}

#[tokio::test]
async fn the_traffic_switch_is_checked_before_the_monitoring_one() {
    let both_off = PasskeyGate {
        readiness: Readiness {
            traffic_enabled: false,
            monitoring_ready: false,
        },
        ..TRAFFIC_OFF
    };

    assert_eq!(both_off.refusal(), Some(TRAFFIC_DISABLED));
    assert_eq!(MONITORING_OFF.refusal(), Some(MONITORING_NOT_READY));
    assert_eq!(OPEN.refusal(), None);
}

#[tokio::test]
async fn a_passkey_path_passes_when_both_switches_are_on() {
    let (status, body, _type) = send(OPEN, post_to("/api/passkeys/signup/options")).await;

    assert_eq!((status, body.as_str()), (StatusCode::OK, "reached"));
}

#[tokio::test]
async fn nothing_is_checked_outside_production() {
    let development = PasskeyGate {
        production: false,
        ..TRAFFIC_OFF
    };

    let (rest, _body, _type) = send(development, post_to("/api/passkeys/signin/complete")).await;
    let (mutation, _body, _type) = send(
        development,
        graphql("mutation { passkeySignInOptionsUser(input: {}) { clientMutationId } }"),
    )
    .await;

    assert_eq!(rest, StatusCode::OK);
    assert_eq!(mutation, StatusCode::OK);
}

#[rstest]
#[case("/api/users")]
#[case("/api/passkeys/other/options")]
#[case("/api/passkeys/signin/other")]
#[tokio::test]
async fn other_paths_are_not_passkey_traffic(#[case] path: &str) {
    let (status, _body, _type) = send(TRAFFIC_OFF, post_to(path)).await;

    assert!(status != StatusCode::SERVICE_UNAVAILABLE, "{path}");
}

#[tokio::test]
async fn only_a_post_to_a_passkey_path_is_passkey_traffic() {
    let request = Request::builder()
        .method(Method::GET)
        .uri("/api/passkeys/signin/options")
        .body(Body::empty())
        .unwrap();

    let (status, _body, _type) = send(TRAFFIC_OFF, request).await;

    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
}

#[rstest]
#[case("passkeySignUpOptionsUser")]
#[case("passkeySignUpCompleteUser")]
#[case("passkeySignInOptionsUser")]
#[case("passkeySignInCompleteUser")]
#[case("passkeyRegistrationOptionsUser")]
#[case("passkeyRegistrationCompleteUser")]
#[tokio::test]
async fn every_passkey_graphql_mutation_is_unavailable_in_production(#[case] field: &str) {
    let query = format!("mutation {{ {field}(input: {{}}) {{ clientMutationId }} }}");

    let (status, body, _type) = send(TRAFFIC_OFF, graphql(&query)).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let document: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(document["type"], PROBLEM_TYPE);
}

#[tokio::test]
async fn a_graphql_mutation_that_is_not_a_passkey_one_passes() {
    let (status, body, _type) = send(
        TRAFFIC_OFF,
        graphql("mutation { signInUser(input: {}) { clientMutationId } }"),
    )
    .await;

    assert_eq!((status, body.as_str()), (StatusCode::OK, "reached"));
}

#[tokio::test]
async fn a_graphql_request_without_a_document_passes() {
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/graphql")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();

    let (status, _body, _type) = send(TRAFFIC_OFF, request).await;

    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_passkey_mutation_in_the_url_of_a_get_is_unavailable_too() {
    let uri = "/api/graphql?query=mutation%7BpasskeySignInOptionsUser(input:%7B%7D)%7BclientMutationId%7D%7D";
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .unwrap();

    let (status, _body, _type) = send(TRAFFIC_OFF, request).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_graphql_body_above_the_limit_is_refused_as_too_large() {
    let small = PasskeyGate {
        max_body: 8,
        ..TRAFFIC_OFF
    };

    let (status, _body, _type) = send(
        small,
        graphql("mutation { passkeySignInOptionsUser(input: {}) { clientMutationId } }"),
    )
    .await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn neither_the_url_nor_the_type_of_a_json_request_hides_a_passkey_mutation() {
    let mut request =
        graphql("mutation { passkeySignInOptionsUser(input: {}) { clientMutationId } }");
    *request.uri_mut() = "/api/graphql?operationName=Other".parse().unwrap();
    let json = HeaderValue::from_static("application/json+x");
    request.headers_mut().insert(header::CONTENT_TYPE, json);

    let (status, _body, _type) = send(TRAFFIC_OFF, request).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}
