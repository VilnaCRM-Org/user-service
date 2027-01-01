use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_graphql::{EmptySubscription, Request, Schema, Variables};
use serde_json::json;
use shared_application::http::problem::Problem;
use shared_domain::{Arg, CommandBus, Locale, QueryBus};
use test_support::bus::{FakeCommandBus, FakeQueryBus};
use user_domain::access_token::Principal;
use user_domain::confirmation::{MailLimitScope, ResendTooSoon, SignupMailLimitReached};

use crate::command::resend_confirmation::{ResendConfirmation, ResendConfirmationError};
use crate::error::UserReadError;
use crate::graphql::{UsersMutation, UsersQuery};
use crate::query::get_user::{GetUser, UserView};
use crate::testing::{language_bus, signed_in};

const ID: &str = "8be90127-9840-4235-a6da-39b8debfb222";
const MUTATION: &str = "mutation($input: resendEmailToUserInput!) { \
    resendEmailToUser(input: $input) { clientMutationId user { id email } } }";

fn view() -> UserView {
    UserView {
        id: ID.to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: false,
        has_password: true,
        pending_email: None,
        two_factor_enabled: Some(false),
        avatar_url: None,
    }
}

async fn run(
    outcome: Result<(), ResendConfirmationError>,
    read: Result<UserView, UserReadError>,
    id: &str,
) -> async_graphql::Response {
    let commands = FakeCommandBus::handling(move |_command: ResendConfirmation| outcome.clone());
    execute(Arc::new(commands), read, id, Locale::En).await
}

async fn execute(
    commands: Arc<dyn CommandBus>,
    read: Result<UserView, UserReadError>,
    id: &str,
    locale: Locale,
) -> async_graphql::Response {
    let queries: Arc<dyn QueryBus> =
        Arc::new(FakeQueryBus::answering(move |_query: GetUser| read.clone()));
    let schema = Schema::build(
        UsersQuery::default(),
        UsersMutation::default(),
        EmptySubscription,
    )
    .data(queries)
    .data(commands)
    .finish();
    let input = json!({"clientMutationId": "m1", "id": id});
    let request = Request::new(MUTATION)
        .variables(Variables::from_json(json!({ "input": input })))
        .data::<Principal>(signed_in(ID))
        .data(locale);
    schema.execute(request).await
}

fn iri() -> String {
    format!("/api/users/{ID}")
}

fn extension(response: &async_graphql::Response, name: &str) -> serde_json::Value {
    response.errors[0]
        .extensions
        .as_ref()
        .unwrap()
        .get(name)
        .unwrap()
        .clone()
        .into_json()
        .unwrap()
}

/// The `id` placeholder of the missing-item message that the error carries.
fn quoted_id(response: &async_graphql::Response) -> Arg {
    let source = response.errors[0].source.as_ref().unwrap();
    let problem = source.downcast_ref::<Problem>().unwrap();
    problem.translation().unwrap().args[0].1.clone()
}

#[tokio::test]
async fn the_owner_gets_the_user_back() {
    let response = run(Ok(()), Ok(view()), &iri()).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert_eq!(data["resendEmailToUser"]["clientMutationId"], "m1");
    assert_eq!(data["resendEmailToUser"]["user"]["email"], "a@example.com");
}

#[tokio::test]
async fn an_unknown_user_is_the_missing_item_of_the_iri() {
    let response = run(
        Err(ResendConfirmationError::UserNotFound),
        Ok(view()),
        &iri(),
    )
    .await;

    assert_eq!(extension(&response, "code"), "USER_NOT_FOUND");
    assert_eq!(extension(&response, "status"), 404);
    assert_eq!(
        quoted_id(&response),
        Arg::from(format!("\"{}\"", iri()).as_str())
    );
}

#[tokio::test]
async fn text_that_is_not_an_iri_is_a_missing_item_too() {
    let response = run(Ok(()), Ok(view()), "nonsense").await;
    assert_eq!(extension(&response, "code"), "NOT_FOUND");
    assert_eq!(quoted_id(&response), Arg::from("\"nonsense\""));
}

#[tokio::test]
async fn another_users_account_is_refused() {
    let response = run(Err(ResendConfirmationError::Forbidden), Ok(view()), &iri()).await;
    assert_eq!(extension(&response, "status"), 403);
}

#[tokio::test]
async fn a_resend_that_came_too_early_carries_the_moment_in_retry_at() {
    let response = run(
        Err(ResendConfirmationError::TooSoon(ResendTooSoon {
            retry_at: SystemTime::UNIX_EPOCH,
        })),
        Ok(view()),
        &iri(),
    )
    .await;

    assert_eq!(extension(&response, "code"), "CONFIRMATION_RESEND_TOO_SOON");
    assert_eq!(extension(&response, "status"), 429);
    assert_eq!(extension(&response, "retryAt"), "1970-01-01T00:00:00+00:00");
}

#[tokio::test]
async fn a_read_that_fails_after_the_resend_reports_its_status() {
    let response = run(Ok(()), Err(UserReadError::NotFound), &iri()).await;
    assert_eq!(extension(&response, "status"), 404);
}

#[tokio::test]
async fn a_used_up_mail_limit_carries_its_code() {
    let response = run(
        Err(ResendConfirmationError::MailLimit(SignupMailLimitReached {
            scope: MailLimitScope::Everyone,
            retry_after: Duration::from_mins(1),
        })),
        Ok(view()),
        &iri(),
    )
    .await;

    assert_eq!(extension(&response, "code"), "SIGNUP_DAILY_LIMIT_REACHED");
    assert_eq!(extension(&response, "status"), 429);
}

#[tokio::test]
async fn the_mail_is_asked_for_in_the_language_of_the_request() {
    for locale in Locale::ALL {
        let (bus, languages) = language_bus(|command: &ResendConfirmation| command.locale);

        let response = execute(bus, Ok(view()), &iri(), locale).await;

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(languages.taken(), [locale]);
    }
}
