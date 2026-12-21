use axum::extract::FromRequestParts as _;
use axum::http::header::WWW_AUTHENTICATE;
use axum::http::{Request, StatusCode};
use user_domain::access_token::{Principal, ROLE_USER};

use super::Caller;

fn principal() -> Principal {
    Principal::new("subject".to_owned(), None, vec![ROLE_USER.to_owned()])
}

#[tokio::test]
async fn the_principal_of_the_request_is_the_caller() {
    let request = Request::builder().extension(principal()).body(()).unwrap();
    let (mut parts, ()) = request.into_parts();

    let caller = Caller::from_request_parts(&mut parts, &()).await.unwrap();

    assert_eq!(caller, Caller(principal()));
}

#[tokio::test]
async fn a_request_without_a_principal_is_401_with_the_bearer_challenge() {
    let (mut parts, ()) = Request::builder().body(()).unwrap().into_parts();

    let rejection = Caller::from_request_parts(&mut parts, &())
        .await
        .unwrap_err();

    assert_eq!(rejection.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(rejection.headers()[WWW_AUTHENTICATE], "Bearer");
}
