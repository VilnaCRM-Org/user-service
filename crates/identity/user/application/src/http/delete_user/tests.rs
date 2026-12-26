use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::WWW_AUTHENTICATE;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::Value;
use shared_application::http::ClientAddress;
use shared_domain::CommandBus;
use test_support::bus::FakeCommandBus;
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::deletion::AccountRemovalError;
use user_domain::user::UserRepositoryError;

use super::router;
use crate::command::delete_user::{DeleteUser, UserDeletionError};
use crate::step_up::StepUpError;

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn app(bus: Arc<FakeCommandBus>) -> Router {
    let state: Arc<dyn CommandBus> = bus;
    router::<Arc<dyn CommandBus>>()
        .split_for_parts()
        .0
        .with_state(state)
}

type Outcome = fn() -> Result<(), UserDeletionError>;

fn answering(outcome: Outcome) -> Router {
    app(Arc::new(FakeCommandBus::handling(
        move |_command: DeleteUser| outcome(),
    )))
}

fn principal() -> Principal {
    Principal::new(OWNER.to_owned(), None, vec![ROLE_USER.to_owned()])
}

fn delete(path: &str, signed_in: bool) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::DELETE)
        .uri(path)
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))));
    if signed_in {
        builder = builder.extension(principal());
    }
    builder.body(Body::empty()).unwrap()
}

fn delete_with_body(body: &str) -> Request<Body> {
    Request::builder()
        .method(Method::DELETE)
        .uri(format!("/users/{OWNER}"))
        .header("content-type", "application/json")
        .extension(principal())
        .body(Body::from(body.to_owned()))
        .unwrap()
}

async fn body_of(response: axum::response::Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

#[tokio::test]
async fn the_owner_deletes_the_account_and_gets_204_without_a_body() {
    let response = answering(|| Ok(()))
        .oneshot(delete(&format!("/users/{OWNER}"), true))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(body_of(response).await.len(), 0);
}

#[tokio::test]
async fn the_command_carries_the_id_and_the_principal() {
    let bus = Arc::new(FakeCommandBus::handling(|command: DeleteUser| {
        assert_eq!(command.id, "from-the-path");
        assert_eq!(command.caller, Some(principal()));
        assert_eq!(command.client_address, "198.51.100.4");
        Ok(())
    }));

    let response = app(Arc::clone(&bus))
        .oneshot(delete("/users/from-the-path", true))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(bus.dispatched(), ["DeleteUser"]);
}

#[tokio::test]
async fn a_request_without_a_principal_is_401_and_dispatches_nothing() {
    let bus = Arc::new(FakeCommandBus::handling(|_command: DeleteUser| Ok(())));

    let response = app(Arc::clone(&bus))
        .oneshot(delete(&format!("/users/{OWNER}"), false))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
    assert_eq!(bus.dispatched().len(), 0);
}

#[tokio::test]
async fn another_users_account_is_403() {
    let response = answering(|| Err(UserDeletionError::Forbidden))
        .oneshot(delete(&format!("/users/{OWNER}"), true))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body: Value = serde_json::from_slice(&body_of(response).await).unwrap();
    assert_eq!(body["detail"], "Access Denied.");
}

#[tokio::test]
async fn a_missing_user_is_404() {
    let response = answering(|| Err(UserDeletionError::NotFound))
        .oneshot(delete(&format!("/users/{OWNER}"), true))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_failed_removal_is_500() {
    let outcomes: [Outcome; 2] = [
        || Err(UserDeletionError::Removal(AccountRemovalError::Unavailable)),
        || {
            Err(UserDeletionError::Unavailable(
                UserRepositoryError::Unavailable,
            ))
        },
    ];
    for outcome in outcomes {
        let response = answering(outcome)
            .oneshot(delete(&format!("/users/{OWNER}"), true))
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}

#[tokio::test]
async fn a_bus_without_the_handler_is_500() {
    let response = app(Arc::new(FakeCommandBus::unregistered()))
        .oneshot(delete(&format!("/users/{OWNER}"), true))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
}

#[test]
fn the_route_documents_the_operation_of_the_contract() {
    let (_router, document) = router::<Arc<dyn CommandBus>>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let operation = &document["paths"]["/users/{id}"]["delete"];

    assert_eq!(operation["operationId"], "api_users_id_delete");
    assert_eq!(operation["summary"], "Removes the User resource.");
    assert_eq!(operation["parameters"][0]["schema"]["format"], "uuid");
    let mut statuses: Vec<&str> = operation["responses"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    statuses.sort_unstable();
    assert_eq!(statuses, ["204", "401", "403", "404", "423", "500", "503"]);
}

#[tokio::test]
async fn the_code_of_the_body_travels_in_the_command() {
    let seen = async |body: &'static str, expected: Option<&'static str>| {
        let bus = Arc::new(FakeCommandBus::handling(move |command: DeleteUser| {
            assert_eq!(command.two_factor_code.as_deref(), expected);
            Ok(())
        }));
        let response = app(Arc::clone(&bus))
            .oneshot(delete_with_body(body))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(bus.dispatched(), ["DeleteUser"]);
    };

    seen(r#"{"twoFactorCode":"123456"}"#, Some("123456")).await;
    seen("", None).await;
    seen("not json", None).await;
}

#[tokio::test]
async fn a_refused_step_up_is_403_for_a_stale_sign_in_or_a_missing_code_and_401_for_a_wrong_code() {
    let refusals: [(Outcome, StatusCode); 3] = [
        (
            || {
                Err(UserDeletionError::StepUp(
                    StepUpError::ReauthenticationRequired,
                ))
            },
            StatusCode::FORBIDDEN,
        ),
        (
            || Err(UserDeletionError::StepUp(StepUpError::CodeRequired)),
            StatusCode::FORBIDDEN,
        ),
        (
            || Err(UserDeletionError::StepUp(StepUpError::CodeInvalid)),
            StatusCode::UNAUTHORIZED,
        ),
    ];
    for (outcome, status) in refusals {
        let response = answering(outcome)
            .oneshot(delete(&format!("/users/{OWNER}"), true))
            .await
            .unwrap();

        assert_eq!(response.status(), status);
    }
}

#[test]
fn the_route_documents_the_optional_second_factor_body() {
    let (_router, document) = router::<Arc<dyn CommandBus>>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let operation = &document["paths"]["/users/{id}"]["delete"];

    assert!(operation["requestBody"]["content"]["application/json"].is_object());
    assert_ne!(operation["requestBody"]["required"], true);
}
