//! The router of the four routes over the doubles, and a way to call it.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::Value;
use shared_application::http::ClientAddress;
use tower::ServiceExt as _;
use user_domain::access_token::Principal;

use super::TwoFactorState;
use crate::command::two_factor::doubles::{Parts, Rig, caller};
use crate::http::two_factor_router;

/// The router and the doubles behind it.
pub(crate) struct App {
    pub(crate) router: Router,
    pub(crate) rig: Rig,
}

/// What the router answered.
pub(crate) struct Answer {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Value,
}

/// The router over `parts`.
pub(crate) fn app(parts: Parts) -> App {
    let rig = parts.rig();
    let state = TwoFactorState {
        setup: Arc::new(rig.setup.clone()),
        confirm: Arc::new(rig.confirm.clone()),
        disable: Arc::new(rig.disable.clone()),
        regenerate: Arc::new(rig.regenerate.clone()),
    };
    App {
        router: two_factor_router::<TwoFactorState>()
            .split_for_parts()
            .0
            .with_state(state),
        rig,
    }
}

/// POSTs `body` to `uri` as `principal`, or anonymously.
pub(crate) async fn post(app: &App, uri: &str, body: &str, principal: Option<Principal>) -> Answer {
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(CONTENT_TYPE, "application/json")
        .extension(ClientAddress(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4))))
        .body(Body::from(body.to_owned()))
        .unwrap();
    if let Some(principal) = principal {
        request.extensions_mut().insert(principal);
    }
    let response = app.router.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

/// POSTs `body` to `uri` as the user of the tests.
pub(crate) async fn post_as_user(app: &App, uri: &str, body: &str) -> Answer {
    post(app, uri, body, Some(caller())).await
}
