use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Schema, Variables};
use serde_json::json;
use shared_domain::{CommandBus, Locale, QueryBus, UuidGenerator};
use test_support::id::SequenceUuidGenerator;

use crate::command::create_user::CreateUserError;
use crate::graphql::{UsersMutation, UsersQuery};
use crate::registration_testing::Buses;
use crate::testing::fresh_password;
use user_domain::confirmation::{MailLimitScope, SignupMailLimitReached};
use user_domain::user::UserRepositoryError;

type RegistrationSchema = Schema<UsersQuery, UsersMutation, EmptySubscription>;

fn schema(buses: &Arc<Buses>) -> RegistrationSchema {
    let queries: Arc<dyn QueryBus> = Arc::<Buses>::clone(buses);
    let commands: Arc<dyn CommandBus> = Arc::<Buses>::clone(buses);
    let ids: Arc<dyn UuidGenerator> = Arc::new(SequenceUuidGenerator::starting_at(1));
    Schema::build(
        UsersQuery::default(),
        UsersMutation::default(),
        EmptySubscription,
    )
    .data(queries)
    .data(commands)
    .data(ids)
    .finish()
}

const MUTATION: &str = "mutation($input: createUserInput!) { \
    createUser(input: $input) { clientMutationId user { id email initials confirmed hasPassword } } }";

fn run(buses: &Arc<Buses>, input: &serde_json::Value) -> async_graphql::Response {
    let request = Request::new(MUTATION).variables(Variables::from_json(json!({ "input": input })));
    futures_block(schema(buses).execute(request))
}

fn futures_block<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn input(email: &str, initials: &str, password: &str) -> serde_json::Value {
    json!({"clientMutationId": "m1", "email": email, "initials": initials, "password": password})
}

fn error_code(response: &async_graphql::Response) -> String {
    let error = response.errors.first().unwrap();
    let code = error.extensions.as_ref().unwrap().get("code").unwrap();
    code.clone()
        .into_json()
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_valid_input_returns_the_new_user_and_echoes_the_client_mutation_id() {
    let buses = Buses::new(false);

    let response = run(&buses, &input("Gql@Mail.com", "name surname", "passWORD1"));

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    let payload = &data["createUser"];
    assert_eq!(payload["clientMutationId"], "m1");
    assert_eq!(payload["user"]["email"], "gql@mail.com");
    assert_eq!(payload["user"]["initials"], "name surname");
    assert_eq!(payload["user"]["confirmed"], false);
    assert_eq!(payload["user"]["hasPassword"], true);
    let id = payload["user"]["id"].as_str().unwrap();
    assert!(id.starts_with("/api/users/"));
    assert_eq!(buses.dispatched.lock().unwrap().len(), 1);
}

#[test]
fn the_client_mutation_id_is_optional() {
    let buses = Buses::new(false);

    let response = run(
        &buses,
        &json!({"email": "gql@mail.com", "initials": "ab", "password": "passWORD1"}),
    );

    let data = response.data.into_json().unwrap();
    assert_eq!(
        data["createUser"]["clientMutationId"],
        serde_json::Value::Null
    );
}

#[test]
fn a_taken_address_is_a_validation_error_with_the_violation_listed() {
    let buses = Buses::new(true);

    let response = run(&buses, &input("gql@mail.com", "name", "passWORD1"));

    let error = response.errors.first().unwrap();
    assert_eq!(error.message, "email: email.not.unique");
    assert_eq!(error_code(&response), "VALIDATION_FAILED");
    assert!(buses.dispatched.lock().unwrap().is_empty());
}

#[test]
fn a_broken_rule_names_its_field_in_the_message() {
    let buses = Buses::new(false);

    let response = run(&buses, &input("gql@mail.com", " ", "passWORD1"));

    assert_eq!(
        response.errors.first().unwrap().message,
        "initials: initials.spaces"
    );
}

#[test]
fn an_address_taken_meanwhile_is_a_conflict() {
    let buses = Buses::refusing(CreateUserError::DuplicateEmail {
        email: "gql@mail.com".to_owned(),
    });

    let response = run(&buses, &input("gql@mail.com", "name", "passWORD1"));

    assert_eq!(error_code(&response), "EMAIL_ALREADY_REGISTERED");
}

#[test]
fn a_store_that_fails_is_an_internal_error() {
    let buses = Buses::refusing(CreateUserError::Store(UserRepositoryError::Unavailable));

    let response = run(&buses, &input("gql@mail.com", "name", "passWORD1"));

    assert_eq!(error_code(&response), "INTERNAL_SERVER_ERROR");
}

#[test]
fn the_schema_names_the_input_and_the_payload_as_the_php_contract_does() {
    let sdl = schema(&Buses::new(false)).sdl();

    assert!(sdl.contains("input createUserInput {"));
    assert!(sdl.contains("type createUserPayload {"));
    assert!(sdl.contains("createUser(input: createUserInput!): createUserPayload"));
}

#[test]
fn the_accepted_privacy_version_reaches_the_command() {
    let buses = Buses::new(false);
    let input = json!({
        "email": "gql@mail.com", "initials": "name", "password": "passWORD1",
        "acceptedPrivacyVersion": "2026-12-01"
    });

    let response = run(&buses, &input);

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let dispatched = buses.dispatched.lock().unwrap();
    assert_eq!(
        dispatched[0].accepted_privacy_version.as_deref(),
        Some("2026-12-01")
    );
}

#[test]
fn a_used_up_day_has_its_own_code_and_an_unknown_version_is_a_validation_error() {
    let used_up = Buses::refusing(CreateUserError::MailLimit(SignupMailLimitReached {
        scope: MailLimitScope::Everyone,
        retry_after: std::time::Duration::from_mins(1),
    }));
    let unknown = Buses::refusing(CreateUserError::UnknownPrivacyVersion);
    let input = json!({"email": "gql@mail.com", "initials": "name", "password": "passWORD1"});

    let limited = run(&used_up, &input);
    let refused = run(&unknown, &input);

    assert_eq!(error_code(&limited), "SIGNUP_DAILY_LIMIT_REACHED");
    assert_eq!(error_code(&refused), "VALIDATION_FAILED");
    let extensions = refused.errors.first().unwrap().extensions.as_ref().unwrap();
    let violations = extensions.get("violations").unwrap().clone();
    assert_eq!(
        violations.into_json().unwrap()[0]["code"],
        "PRIVACY_VERSION_UNKNOWN"
    );
}

#[test]
fn the_account_is_registered_in_the_language_of_the_request() {
    for locale in Locale::ALL {
        let buses = Buses::new(false);
        let request = Request::new(MUTATION)
            .variables(Variables::from_json(
                json!({ "input": input("gql@mail.com", "name surname", &fresh_password()) }),
            ))
            .data(locale);

        let response = futures_block(schema(&buses).execute(request));

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(buses.dispatched.lock().unwrap()[0].locale, locale);
    }
}
