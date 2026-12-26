use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::WWW_AUTHENTICATE;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use shared_application::http::ClientAddress;
use shared_domain::CommandBus;
use test_support::bus::FakeCommandBus;
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::user::UserRepositoryError;

use super::router;
use crate::command::remove_avatar::{RemoveAvatar, RemoveAvatarError};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

type Outcome = fn() -> Result<(), RemoveAvatarError>;

fn answering(outcome: Outcome) -> Router {
    let bus: Arc<dyn CommandBus> =
        Arc::new(FakeCommandBus::handling(move |command: RemoveAvatar| {
            assert_eq!(command.id, OWNER);
            assert_eq!(command.client_address, "198.51.100.4");
            outcome()
        }));
    router::<Arc<dyn CommandBus>>()
        .split_for_parts()
        .0
        .with_state(bus)
}

fn delete(signed_in: bool) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/users/{OWNER}/avatar"))
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))));
    if signed_in {
        builder = builder.extension(Principal::new(
            OWNER.to_owned(),
            None,
            vec![ROLE_USER.to_owned()],
        ));
    }
    builder.body(Body::empty()).unwrap()
}

#[tokio::test]
async fn the_owner_gets_204_without_a_body() {
    let response = answering(|| Ok(())).oneshot(delete(true)).await.unwrap();

    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty()
    );
}

#[tokio::test]
async fn a_caller_without_a_token_gets_401_with_the_challenge() {
    let response = answering(|| Ok(())).oneshot(delete(false)).await.unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test]
async fn the_failures_are_404_403_and_500() {
    let cases: [(Outcome, StatusCode); 3] = [
        (|| Err(RemoveAvatarError::NotFound), StatusCode::NOT_FOUND),
        (|| Err(RemoveAvatarError::Forbidden), StatusCode::FORBIDDEN),
        (
            || Err(RemoveAvatarError::Users(UserRepositoryError::Unavailable)),
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    ];
    for (outcome, status) in cases {
        let response = answering(outcome).oneshot(delete(true)).await.unwrap();
        assert_eq!(response.status(), status);
    }
}
