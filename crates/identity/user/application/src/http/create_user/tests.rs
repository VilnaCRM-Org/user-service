use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use tower::ServiceExt as _;

use super::router;
use crate::command::create_user::CreateUserError;
use crate::registration_testing::{Buses, RegistrationState};
use crate::testing::{LANGUAGES, send_in};
use user_domain::confirmation::{MailLimitScope, SignupMailLimitReached};
use user_domain::user::UserRepositoryError;

fn app(buses: &Arc<Buses>) -> Router {
    let (router, _document) = router::<RegistrationState>().split_for_parts();
    router.with_state(RegistrationState::over(buses))
}

async fn post(buses: &Arc<Buses>, accept: Option<&str>, body: &str) -> (StatusCode, String, Value) {
    let mut request = Request::post("/users").header(header::CONTENT_TYPE, "application/json");
    if let Some(accept) = accept {
        request = request.header(header::ACCEPT, accept);
    }
    let response = app(buses)
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        content_type,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn valid() -> String {
    json!({"email": "Test-Ops@Mail.com", "initials": "name surname", "password": "passWORD1"})
        .to_string()
}

#[tokio::test]
async fn a_valid_body_answers_201_with_the_new_account() {
    let buses = Buses::new(false);

    let (status, content_type, body) = post(&buses, None, &valid()).await;

    assert_eq!(status, StatusCode::CREATED);
    assert!(content_type.starts_with("application/json"));
    assert_eq!(body["email"], "test-ops@mail.com");
    assert_eq!(body["initials"], "name surname");
    assert_eq!(body["confirmed"], false);
    assert_eq!(body["hasPassword"], true);
    assert_eq!(body["avatarUrl"], Value::Null);
    assert_eq!(body["pendingEmail"], Value::Null);
    assert!(body.get("twoFactorEnabled").is_none());
    assert!(body.get("password").is_none());
    let dispatched = buses.dispatched.lock().unwrap();
    assert_eq!(dispatched.len(), 1);
    assert_eq!(body["id"], dispatched[0].id.to_string());
    assert_eq!(dispatched[0].email, "test-ops@mail.com");
    assert_eq!(*buses.asked.lock().unwrap(), vec!["Test-Ops@Mail.com"]);
}

#[tokio::test]
async fn json_ld_is_served_when_asked_for() {
    let buses = Buses::new(false);

    let (status, content_type, body) = post(&buses, Some("application/ld+json"), &valid()).await;

    assert_eq!(status, StatusCode::CREATED);
    assert!(content_type.starts_with("application/ld+json"));
    assert_eq!(body["@type"], "User");
}

#[tokio::test]
async fn an_unsupported_format_answers_406_before_any_work() {
    let buses = Buses::new(false);

    let (status, _content_type, _body) = post(&buses, Some("text/html"), &valid()).await;

    assert_eq!(status, StatusCode::NOT_ACCEPTABLE);
    assert!(buses.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_empty_object_answers_422_with_three_violations() {
    let buses = Buses::new(false);

    let (status, content_type, body) = post(&buses, None, "{}").await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(content_type, "application/problem+json");
    let violations = body["violations"].as_array().unwrap();
    assert_eq!(violations.len(), 3);
    assert_eq!(violations[0]["propertyPath"], "email");
    assert_eq!(violations[1]["propertyPath"], "initials");
    assert_eq!(violations[2]["propertyPath"], "password");
    assert!(
        violations
            .iter()
            .all(|violation| violation["message"] == "not.blank")
    );
    assert!(buses.dispatched.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_taken_address_answers_422_and_dispatches_nothing() {
    let buses = Buses::new(true);

    let (status, _content_type, body) = post(&buses, None, &valid()).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["violations"][0]["message"], "email.not.unique");
    assert_eq!(body["violations"][0]["propertyPath"], "email");
    assert!(buses.dispatched.lock().unwrap().is_empty());
}

#[tokio::test]
async fn every_broken_rule_is_reported_in_one_document() {
    let buses = Buses::new(true);
    let body = json!({"email": "test", "initials": " ", "password": "pass"}).to_string();

    let (status, _content_type, body) = post(&buses, None, &body).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let messages: Vec<&str> = body["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|violation| violation["message"].as_str().unwrap())
        .collect();
    assert!(messages.contains(&"email.invalid"));
    assert!(messages.contains(&"email.not.unique"));
    assert!(messages.contains(&"initials.spaces"));
    assert!(messages.contains(&"password.invalid.length"));
    assert!(messages.contains(&"password.missing.number"));
    assert!(messages.contains(&"password.missing.uppercase"));
}

#[tokio::test]
async fn an_unknown_member_answers_400() {
    let buses = Buses::new(false);
    let body = json!({"email": "a@b.co", "initials": "ab", "password": "passWORD1", "admin": true})
        .to_string();

    let (status, _content_type, _body) = post(&buses, None, &body).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_member_of_the_wrong_type_answers_400() {
    let buses = Buses::new(false);

    let (status, _content_type, _body) = post(&buses, None, r#"{"email": 5}"#).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_address_taken_meanwhile_answers_409() {
    let buses = Buses::refusing(CreateUserError::DuplicateEmail {
        email: "test-ops@mail.com".to_owned(),
    });

    let (status, content_type, body) = post(&buses, None, &valid()).await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(content_type, "application/problem+json");
    assert_eq!(body["detail"], "email.not.unique");
}

#[tokio::test]
async fn the_accepted_privacy_version_reaches_the_command_and_is_optional() {
    let buses = Buses::new(false);
    let mut body: Value = serde_json::from_str(&valid()).unwrap();
    body["acceptedPrivacyVersion"] = json!("2026-12-01");

    let (with, _content_type, answer) = post(&buses, None, &body.to_string()).await;
    body["acceptedPrivacyVersion"] = Value::Null;
    let (null, _content_type, _answer) = post(&buses, None, &body.to_string()).await;
    let (without, _content_type, _answer) = post(&buses, None, &valid()).await;

    assert_eq!([with, null, without], [StatusCode::CREATED; 3]);
    assert!(!answer.to_string().contains("2026-12-01"));
    let versions: Vec<Option<String>> = buses
        .dispatched
        .lock()
        .unwrap()
        .iter()
        .map(|command| command.accepted_privacy_version.clone())
        .collect();
    assert_eq!(versions, [Some("2026-12-01".to_owned()), None, None]);
}

#[tokio::test]
async fn an_unknown_privacy_version_answers_422_with_its_code() {
    let buses = Buses::refusing(CreateUserError::UnknownPrivacyVersion);

    let (status, content_type, body) = post(&buses, None, &valid()).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(content_type, "application/problem+json");
    assert_eq!(
        body["violations"],
        json!([{
            "propertyPath": "acceptedPrivacyVersion",
            "message": "privacy.version.unknown",
            "code": "PRIVACY_VERSION_UNKNOWN"
        }])
    );
}

#[tokio::test]
async fn a_used_up_day_answers_429_with_its_code() {
    let buses = Buses::refusing(CreateUserError::MailLimit(SignupMailLimitReached {
        scope: MailLimitScope::Everyone,
        retry_after: std::time::Duration::from_mins(1),
    }));

    let (status, _content_type, body) = post(&buses, None, &valid()).await;

    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(body["code"], "SIGNUP_DAILY_LIMIT_REACHED");
    assert_eq!(body["type"], "/errors/429");
}

#[tokio::test]
async fn a_store_that_fails_answers_500_with_the_reason_phrase() {
    let buses = Buses::refusing(CreateUserError::Store(UserRepositoryError::Unavailable));

    let (status, _content_type, body) = post(&buses, None, &valid()).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body["detail"], "Internal Server Error");
}

#[tokio::test]
async fn a_failing_lookup_of_the_address_answers_500() {
    let buses = Buses::lookup_failing();

    let (status, _content_type, _body) = post(&buses, None, &valid()).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(buses.dispatched.lock().unwrap().is_empty());
}

#[test]
fn the_route_is_documented_as_the_php_contract_names_it() {
    let (_router, document) = router::<RegistrationState>().split_for_parts();
    let document = serde_json::to_value(document).unwrap();
    let operation = &document["paths"]["/users"]["post"];

    assert_eq!(operation["operationId"], "create_http");
    assert_eq!(operation["tags"][0], "User");
    assert_eq!(operation["summary"], "Creates a User resource.");
    let mut statuses: Vec<&str> = operation["responses"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    statuses.sort_unstable();
    assert_eq!(
        statuses,
        [
            "201", "400", "406", "409", "413", "415", "422", "429", "500", "503"
        ]
    );
}

#[tokio::test]
async fn the_account_is_registered_in_the_language_of_the_request() {
    for (tag, locale) in LANGUAGES {
        let buses = Buses::new(false);
        let request = Request::post("/users")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(valid()))
            .unwrap();

        let status = send_in(app(&buses), request, tag).await;

        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(buses.dispatched.lock().unwrap()[0].locale, locale, "{tag}");
    }
}
