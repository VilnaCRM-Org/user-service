use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::FromRef;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use test_support::bus::{FakeCommandBus, FakeQueryBus};
use test_support::id::SequenceUuidGenerator;
use tower::ServiceExt as _;
use user_domain::access_token::{Principal, ROLE_SERVICE, ROLE_USER, SCOPE_USERS_CREATE};
use user_domain::user::UserRepositoryError;

use super::{BatchState, router};
use crate::command::create_user::CreateUserError;
use crate::command::create_user_batch::CreateUserBatch;
use crate::error::UserReadError;
use crate::query::email_taken::EmailTaken;
use crate::query::get_user::UserView;
use crate::testing::{LANGUAGES, send_in};

#[derive(Clone, FromRef)]
struct State {
    batch: BatchState,
}

fn view(email: &str, id: &str) -> UserView {
    UserView {
        id: id.to_owned(),
        email: email.to_owned(),
        initials: "name surname".to_owned(),
        confirmed: false,
        has_password: true,
        pending_email: None,
        two_factor_enabled: None,
        avatar_url: None,
    }
}

fn queries(taken: &'static [&'static str]) -> Arc<FakeQueryBus> {
    Arc::new(FakeQueryBus::answering(move |query: EmailTaken| {
        Ok::<_, UserReadError>(taken.contains(&query.email.as_str()))
    }))
}

fn commands() -> Arc<FakeCommandBus> {
    Arc::new(FakeCommandBus::handling(|command: CreateUserBatch| {
        let views = command
            .users
            .iter()
            .map(|user| view(&user.email, &user.id.to_string()))
            .collect();
        command.outcome.put(views);
        Ok::<(), CreateUserError>(())
    }))
}

fn app(queries: Arc<FakeQueryBus>, commands: Arc<FakeCommandBus>, max: usize) -> Router {
    router::<State>().split_for_parts().0.with_state(State {
        batch: BatchState {
            queries,
            commands,
            ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            max_size: max,
        },
    })
}

fn service() -> Principal {
    unscoped_service().with_scopes(vec![SCOPE_USERS_CREATE.to_owned()])
}

/// A service token that holds the role and not the scope.
fn unscoped_service() -> Principal {
    Principal::new("client".to_owned(), None, vec![ROLE_SERVICE.to_owned()])
}

fn user_principal() -> Principal {
    Principal::new("someone".to_owned(), None, vec![ROLE_USER.to_owned()])
}

async fn post(
    app: Router,
    principal: Option<Principal>,
    body: &str,
) -> (StatusCode, String, Value) {
    let mut request =
        Request::post("/users/batch").header(header::CONTENT_TYPE, "application/json");
    if let Some(principal) = principal {
        request = request.extension(principal);
    }
    let response = app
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

fn entry(email: &str) -> Value {
    json!({"email": email, "initials": "name surname", "password": "passWORD1"})
}

fn body(users: &[Value]) -> String {
    json!({ "users": users }).to_string()
}

#[tokio::test]
async fn a_service_registers_a_batch_and_gets_201_with_a_json_list() {
    let commands = commands();
    let app = app(queries(&[]), Arc::clone(&commands), 100);

    let (status, content_type, answer) = post(
        app,
        Some(service()),
        &body(&[entry("Batch1@mail.com"), entry("batch2@mail.com")]),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert!(content_type.starts_with("application/json"));
    let list = answer.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["email"], "batch1@mail.com");
    assert_eq!(list[0]["id"], "00000000-0000-7000-8000-000000000001");
    assert_eq!(list[1]["confirmed"], false);
    assert_eq!(list[1]["hasPassword"], true);
    assert_eq!(commands.dispatched(), ["CreateUserBatch"]);
}

#[tokio::test]
async fn a_caller_without_the_service_role_gets_403_and_nothing_runs() {
    let queries = queries(&[]);
    let commands = commands();
    let app = app(Arc::clone(&queries), Arc::clone(&commands), 100);

    let (status, _type, answer) =
        post(app, Some(user_principal()), &body(&[entry("a@b.co")])).await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(answer["detail"], "Access Denied.");
    assert_eq!(queries.asked(), Vec::<&str>::new());
    assert_eq!(commands.dispatched(), Vec::<&str>::new());
}

#[tokio::test]
async fn a_service_token_without_the_scope_gets_403_insufficient_scope_and_nothing_runs() {
    let queries = queries(&[]);
    let commands = commands();
    let app = app(Arc::clone(&queries), Arc::clone(&commands), 100);
    let request = Request::post("/users/batch")
        .header(header::CONTENT_TYPE, "application/json")
        .extension(unscoped_service())
        .body(Body::from(body(&[entry("a@b.co")])))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        response
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .and_then(|value| value.to_str().ok()),
        Some("Bearer error=\"insufficient_scope\", scope=\"users:create\"")
    );
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let answer: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(answer["status"], 403);
    assert_eq!(
        answer["detail"],
        "The access token lacks the \"users:create\" scope this operation needs."
    );
    assert_eq!(queries.asked(), Vec::<&str>::new());
    assert_eq!(commands.dispatched(), Vec::<&str>::new());
}

#[tokio::test]
async fn a_caller_that_is_not_authenticated_gets_401() {
    let (status, _type, _answer) = post(
        app(queries(&[]), commands(), 100),
        None,
        &body(&[entry("a@b.co")]),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_empty_batch_answers_422_before_any_lookup() {
    let queries = queries(&[]);
    let commands = commands();
    let app = app(Arc::clone(&queries), Arc::clone(&commands), 100);

    let (status, _type, answer) = post(app, Some(service()), &body(&[])).await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer["violations"][0]["propertyPath"], "users");
    assert_eq!(answer["violations"][0]["message"], "batch.empty");
    assert_eq!(queries.asked(), Vec::<&str>::new());
    assert_eq!(commands.dispatched(), Vec::<&str>::new());
}

#[tokio::test]
async fn a_body_without_users_is_an_empty_batch() {
    let (status, _type, answer) =
        post(app(queries(&[]), commands(), 100), Some(service()), "{}").await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer["violations"][0]["message"], "batch.empty");
}

#[tokio::test]
async fn a_batch_over_the_maximum_or_with_a_duplicate_answers_422_before_any_lookup() {
    let queries = queries(&[]);
    let app_large = app(Arc::clone(&queries), commands(), 1);
    let (status, _type, answer) = post(
        app_large,
        Some(service()),
        &body(&[entry("a@b.co"), entry("c@d.co")]),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer["violations"][0]["message"], "batch.too_large?max=1");

    let (status, _type, answer) = post(
        app(Arc::clone(&queries), commands(), 100),
        Some(service()),
        &body(&[entry("a@b.co"), entry("A@B.co")]),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer["violations"][0]["message"], "batch.email.duplicate");
    assert_eq!(queries.asked(), Vec::<&str>::new());
}

#[tokio::test]
async fn an_address_that_an_account_owns_answers_422_for_its_entry() {
    let commands = commands();
    let app = app(queries(&["taken@mail.com"]), Arc::clone(&commands), 100);

    let (status, _type, answer) = post(
        app,
        Some(service()),
        &body(&[entry("free@mail.com"), entry("taken@mail.com")]),
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(answer["violations"][0]["propertyPath"], "users[1].email");
    assert_eq!(answer["violations"][0]["message"], "email.not.unique");
    assert_eq!(commands.dispatched(), Vec::<&str>::new());
}

#[tokio::test]
async fn text_that_is_no_text_answers_400() {
    let users = [json!({"email": "a@b.co", "initials": 1, "password": "passWORD1"})];

    let (status, _type, answer) = post(
        app(queries(&[]), commands(), 100),
        Some(service()),
        &body(&users),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["status"], 400);
}

#[tokio::test]
async fn a_body_that_is_not_the_expected_json_answers_400() {
    let app = app(queries(&[]), commands(), 100);

    let (status, _type, _answer) =
        post(app, Some(service()), r#"{"users": "text", "extra": 1}"#).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_failed_lookup_answers_500() {
    let queries = Arc::new(FakeQueryBus::answering(|_query: EmailTaken| {
        Err::<bool, _>(UserReadError::Unavailable(UserRepositoryError::Unavailable))
    }));

    let (status, _type, _answer) = post(
        app(queries, commands(), 100),
        Some(service()),
        &body(&[entry("a@b.co")]),
    )
    .await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn an_address_taken_meanwhile_answers_409() {
    let commands = Arc::new(FakeCommandBus::handling(|_command: CreateUserBatch| {
        Err(CreateUserError::DuplicateEmail {
            email: "a@b.co".to_owned(),
        })
    }));

    let (status, _type, _answer) = post(
        app(queries(&[]), commands, 100),
        Some(service()),
        &body(&[entry("a@b.co")]),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_batch_whose_outcome_stays_empty_answers_an_empty_list() {
    let commands = Arc::new(FakeCommandBus::handling(|_command: CreateUserBatch| {
        Ok::<(), CreateUserError>(())
    }));

    let (status, _type, answer) = post(
        app(queries(&[]), commands, 100),
        Some(service()),
        &body(&[entry("a@b.co")]),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(answer, json!([]));
}

#[tokio::test]
async fn every_account_of_a_batch_is_registered_in_the_language_of_the_request() {
    for (tag, locale) in LANGUAGES {
        let commands = Arc::new(FakeCommandBus::handling(move |command: CreateUserBatch| {
            assert_eq!(command.users.len(), 2);
            assert!(command.users.iter().all(|user| user.locale == locale));
            command.outcome.put(vec![]);
            Ok::<(), CreateUserError>(())
        }));
        let request = Request::post("/users/batch")
            .header(header::CONTENT_TYPE, "application/json")
            .extension(service())
            .body(Body::from(body(&[entry("a@b.co"), entry("c@d.co")])))
            .unwrap();

        let status = send_in(app(queries(&[]), Arc::clone(&commands), 100), request, tag).await;

        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(commands.dispatched(), ["CreateUserBatch"]);
    }
}
