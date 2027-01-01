use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::FromRef;
use axum::http::header::{CONTENT_TYPE, WWW_AUTHENTICATE};
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::Value;
use shared_application::http::ClientAddress;
use shared_domain::port::storage::StorageError;
use shared_domain::{CommandBus, QueryBus};
use test_support::bus::{FakeCommandBus, FakeQueryBus};
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::avatar::AvatarError;
use user_domain::user::UserRepositoryError;

use super::router;
use crate::command::upload_avatar::{UploadAvatar, UploadAvatarError};
use crate::error::UserReadError;
use crate::query::get_user::{GetUser, UserView};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const BOUNDARY: &str = "XBOUNDARYX";

#[derive(Clone, FromRef)]
struct State {
    commands: Arc<dyn CommandBus>,
    queries: Arc<dyn QueryBus>,
}

type Outcome = fn(&UploadAvatar) -> Result<(), UploadAvatarError>;

fn view() -> UserView {
    UserView {
        id: OWNER.to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: true,
        has_password: true,
        pending_email: None,
        two_factor_enabled: Some(false),
        avatar_url: Some(
            "https://cdn.example.com/0123456789abcdef0123456789abcdef.webp".to_owned(),
        ),
    }
}

fn app(outcome: Outcome, read: Result<UserView, UserReadError>) -> Router {
    let commands: Arc<dyn CommandBus> =
        Arc::new(FakeCommandBus::handling(move |command: UploadAvatar| {
            outcome(&command)
        }));
    let queries: Arc<dyn QueryBus> =
        Arc::new(FakeQueryBus::answering(move |_query: GetUser| read.clone()));
    router::<State>()
        .split_for_parts()
        .0
        .with_state(State { commands, queries })
}

fn principal() -> Principal {
    Principal::new(OWNER.to_owned(), None, vec![ROLE_USER.to_owned()])
}

fn part(name: &str, file_name: Option<&str>, content: &[u8]) -> Vec<u8> {
    let disposition = file_name.map_or_else(
        || format!("form-data; name=\"{name}\""),
        |file| format!("form-data; name=\"{name}\"; filename=\"{file}\""),
    );
    let mut bytes =
        format!("--{BOUNDARY}\r\nContent-Disposition: {disposition}\r\n\r\n").into_bytes();
    bytes.extend_from_slice(content);
    bytes.extend_from_slice(b"\r\n");
    bytes
}

fn multipart(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut body = parts.concat();
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    body
}

fn post(body: Vec<u8>, content_type: &str, signed_in: bool) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(format!("/users/{OWNER}/avatar"))
        .header(CONTENT_TYPE, content_type)
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))));
    if signed_in {
        builder = builder.extension(principal());
    }
    builder.body(Body::from(body)).unwrap()
}

fn form(body: Vec<u8>) -> Request<Body> {
    post(
        body,
        &format!("multipart/form-data; boundary={BOUNDARY}"),
        true,
    )
}

async fn json_of(response: axum::response::Response) -> Value {
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

#[tokio::test]
async fn the_owner_uploads_a_file_part_and_gets_the_user_with_the_avatar_url() {
    let app = app(
        |command| {
            assert_eq!(command.id, OWNER);
            assert_eq!(command.client_address, "198.51.100.4");
            assert_eq!(command.upload, Ok(b"bytes".to_vec()));
            Ok(())
        },
        Ok(view()),
    );

    let response = app
        .oneshot(form(multipart(&[part("avatar", Some("a.png"), b"bytes")])))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = json_of(response).await;
    assert_eq!(
        body["avatarUrl"],
        "https://cdn.example.com/0123456789abcdef0123456789abcdef.webp"
    );
}

#[tokio::test]
async fn other_parts_are_skipped_until_the_file_part_named_avatar() {
    let app = app(
        |command| {
            assert_eq!(command.upload, Ok(b"bytes".to_vec()));
            Ok(())
        },
        Ok(view()),
    );
    let body = multipart(&[
        part("other", Some("o.png"), b"no"),
        part("avatar", None, b"text"),
        part("avatar", Some("a.png"), b"bytes"),
    ]);

    let response = app.oneshot(form(body)).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_body_without_the_file_part_reaches_the_handler_as_a_missing_part() {
    for body in [
        multipart(&[]),
        multipart(&[part("avatar", None, b"text")]),
        b"not multipart at all".to_vec(),
    ] {
        let app = app(
            |command| {
                assert_eq!(command.upload, Err(AvatarError::MissingPart));
                Err(UploadAvatarError::Invalid(AvatarError::MissingPart))
            },
            Ok(view()),
        );

        let response = app.oneshot(form(body)).await.unwrap();

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn a_multipart_type_without_a_boundary_is_a_missing_part_and_not_a_415() {
    for content_type in ["multipart/form-data", "Multipart/Form-Data ; charset=utf-8"] {
        let app = app(
            |command| {
                assert_eq!(command.upload, Err(AvatarError::MissingPart));
                Err(UploadAvatarError::Invalid(AvatarError::MissingPart))
            },
            Ok(view()),
        );

        let response = app
            .oneshot(post(Vec::new(), content_type, true))
            .await
            .unwrap();

        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{content_type}"
        );
    }
}

#[tokio::test]
async fn a_request_without_a_content_type_is_415() {
    let request = Request::builder()
        .method(Method::POST)
        .uri(format!("/users/{OWNER}/avatar"))
        .extension(principal())
        .body(Body::empty())
        .unwrap();

    let response = app(|_| Ok(()), Ok(view())).oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn a_file_that_stops_in_the_middle_is_an_upload_failure() {
    let app = app(
        |command| {
            assert_eq!(command.upload, Err(AvatarError::UploadFailed));
            Err(UploadAvatarError::Invalid(AvatarError::UploadFailed))
        },
        Ok(view()),
    );
    let mut body = part("avatar", Some("a.png"), b"bytes");
    body.truncate(body.len() - 2);

    let response = app.oneshot(form(body)).await.unwrap();

    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn a_body_that_is_not_multipart_is_415() {
    let response = app(|_| Ok(()), Ok(view()))
        .oneshot(post(b"{}".to_vec(), "application/json", true))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(
        json_of(response).await["detail"],
        "The content type of the request is not supported."
    );
}

#[tokio::test]
async fn a_body_over_the_limit_is_413() {
    let router = app(|_| Ok(()), Ok(view())).layer(axum::extract::DefaultBodyLimit::max(64));
    let body = multipart(&[part("avatar", Some("a.png"), &[0_u8; 4096])]);

    let response = router.oneshot(form(body)).await.unwrap();

    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn a_caller_without_a_token_gets_401_with_the_challenge() {
    let body = multipart(&[part("avatar", Some("a.png"), b"x")]);
    let response = app(|_| Ok(()), Ok(view()))
        .oneshot(post(
            body,
            &format!("multipart/form-data; boundary={BOUNDARY}"),
            false,
        ))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()[WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test]
async fn the_failures_of_the_handler_are_their_statuses() {
    let cases: [(Outcome, StatusCode); 6] = [
        (|_| Err(UploadAvatarError::NotFound), StatusCode::NOT_FOUND),
        (|_| Err(UploadAvatarError::Forbidden), StatusCode::FORBIDDEN),
        (
            |_| Err(UploadAvatarError::Invalid(AvatarError::NotAccepted)),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            |_| Err(UploadAvatarError::EncodingFailed),
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        (
            |_| Err(UploadAvatarError::Storage(StorageError::new("down"))),
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        (
            |_| Err(UploadAvatarError::Users(UserRepositoryError::Unavailable)),
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    ];
    for (outcome, status) in cases {
        let body = multipart(&[part("avatar", Some("a.png"), b"x")]);
        let response = app(outcome, Ok(view())).oneshot(form(body)).await.unwrap();
        assert_eq!(response.status(), status);
    }
}

#[tokio::test]
async fn a_read_that_fails_after_the_upload_is_answered_with_its_status() {
    let body = multipart(&[part("avatar", Some("a.png"), b"x")]);
    let response = app(|_| Ok(()), Err(UserReadError::NotFound))
        .oneshot(form(body))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
