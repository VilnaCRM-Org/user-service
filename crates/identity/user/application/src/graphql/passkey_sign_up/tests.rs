use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema, Value, Variables};
use serde_json::{Value as Json, json};
use shared_application::http::ClientDetails;
use shared_domain::Locale;
use test_support::users::{InMemoryUsers, record};

use super::{
    COMPLETE_ID, COMPLETE_IRI, OPTIONS_ID, OPTIONS_IRI, PasskeySignUpMutation, credential_of,
    json_to_value,
};
use crate::command::passkey_sign_up::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, FakeVerifier, Parts, Rig, context,
};
use crate::graphql::UsersQuery;
use user_domain::passkey::PasskeyError;

const FIELDS: &str = "clientMutationId user { id _id success twoFactorEnabled accessToken refreshToken pendingSessionId challengeId publicKey credentialId otpauthUri secret recoveryCodes recoveryCodesRemaining warning }";

fn schema(rig: &Rig) -> Schema<UsersQuery, PasskeySignUpMutation, EmptySubscription> {
    Schema::build(
        UsersQuery::default(),
        PasskeySignUpMutation,
        EmptySubscription,
    )
    .data(Arc::new(rig.handler.clone()))
    .finish()
}

async fn run(rig: &Rig, mutation: &str, input: &Json) -> Response {
    run_in(rig, mutation, input, Locale::En).await
}

async fn run_in(rig: &Rig, mutation: &str, input: &Json, locale: Locale) -> Response {
    let query = format!(
        "mutation($input: {mutation}Input!) {{ {mutation}(input: $input) {{ {FIELDS} }} }}"
    );
    let client = ClientDetails {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "graphql-tests".to_owned(),
    };
    schema(rig)
        .execute(
            Request::new(query)
                .variables(Variables::from_json(json!({ "input": input })))
                .data(client)
                .data(locale),
        )
        .await
}

fn data(response: &Response) -> Json {
    serde_json::to_value(&response.data).unwrap()
}

fn error(response: &Response) -> Json {
    serde_json::to_value(&response.errors[0]).unwrap()
}

fn options_input() -> Json {
    json!({"clientMutationId": "m1", "email": "ann@example.com", "initials": "Ann Lee"})
}

fn complete_input(extra: &Json) -> Json {
    let mut input = json!({
        "clientMutationId": "m2",
        "challengeId": CHALLENGE_ID,
        "credential": {"id": CREDENTIAL_ID, "response": {}},
    });
    for (key, value) in extra.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

#[tokio::test]
async fn the_first_step_answers_the_options_in_the_payload() {
    let rig = Parts::default().rig();

    let response = run(&rig, "passkeySignUpOptionsUser", &options_input()).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let payload = &data(&response)["passkeySignUpOptionsUser"];
    assert_eq!(payload["clientMutationId"], "m1");
    let user = &payload["user"];
    assert_eq!(user["id"], OPTIONS_IRI);
    assert_eq!(user["_id"], OPTIONS_ID);
    assert_eq!(user["success"], true);
    assert_eq!(user["challengeId"], rig.challenges.only().id);
    assert_eq!(user["publicKey"]["challenge"], "Y2hhbGxlbmdl");
    assert_eq!(user["recoveryCodes"], json!([]));
    assert_eq!(user["accessToken"], Json::Null);
}

#[tokio::test]
async fn the_first_step_refuses_a_registered_address_and_broken_input() {
    let users = InMemoryUsers::new().with(record(
        "00000000-0000-0000-0000-000000000009",
        "ann@example.com",
    ));
    let rig = Parts {
        users,
        ..Parts::default()
    }
    .rig();

    let taken = run(&rig, "passkeySignUpOptionsUser", &options_input()).await;
    let broken = run(
        &rig,
        "passkeySignUpOptionsUser",
        &json!({"email": "", "initials": "", "displayName": "Ann"}),
    )
    .await;

    assert!(
        error(&taken)
            .to_string()
            .contains("Email is already registered.")
    );
    assert_eq!(error(&broken)["extensions"]["status"], 422);
}

#[tokio::test]
async fn the_second_step_answers_the_tokens_in_the_payload() {
    let rig = Parts::default().rig().with_challenge(context());

    let response = run(
        &rig,
        "passkeySignUpCompleteUser",
        &complete_input(&json!({"label": "Laptop", "rememberMe": true})),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let payload = &data(&response)["passkeySignUpCompleteUser"];
    assert_eq!(payload["clientMutationId"], "m2");
    let user = &payload["user"];
    assert_eq!(user["id"], COMPLETE_IRI);
    assert_eq!(user["_id"], COMPLETE_ID);
    assert_eq!(user["twoFactorEnabled"], false);
    assert_ne!(user["accessToken"].as_str().unwrap(), "");
    assert_ne!(user["refreshToken"].as_str().unwrap(), "");
    let kept = rig.store.kept();
    assert_eq!(kept.label, "Laptop");
    assert!(kept.session_remember_me);
    assert_eq!(
        kept.session_client,
        Some(("203.0.113.9".to_owned(), "graphql-tests".to_owned()))
    );
}

#[tokio::test]
async fn the_second_step_reports_what_the_domain_refuses() {
    let unknown = run(
        &Parts::default().rig(),
        "passkeySignUpCompleteUser",
        &complete_input(&json!({})),
    )
    .await;
    let rejected = run(
        &Parts {
            verifier: FakeVerifier {
                attestation: Err(PasskeyError::Rejected),
                ..FakeVerifier::default()
            },
            ..Parts::default()
        }
        .rig()
        .with_challenge(context()),
        "passkeySignUpCompleteUser",
        &complete_input(&json!({})),
    )
    .await;

    assert_eq!(error(&unknown)["extensions"]["status"], 401);
    assert!(
        error(&unknown)
            .to_string()
            .contains("Invalid or expired passkey challenge.")
    );
    assert_eq!(error(&rejected)["extensions"]["status"], 401);
}

#[tokio::test]
async fn the_second_step_reports_broken_input_and_a_credential_that_is_no_collection() {
    let rig = Parts::default().rig().with_challenge(context());

    let blank = run(
        &rig,
        "passkeySignUpCompleteUser",
        &complete_input(&json!({"challengeId": ""})),
    )
    .await;
    let scalar = run(
        &rig,
        "passkeySignUpCompleteUser",
        &complete_input(&json!({"credential": "text"})),
    )
    .await;

    assert_eq!(error(&blank)["extensions"]["status"], 422);
    assert_eq!(error(&scalar)["extensions"]["status"], 422);
}

#[tokio::test]
async fn a_schema_without_the_handler_fails_both_mutations() {
    let bare = Schema::build(
        UsersQuery::default(),
        PasskeySignUpMutation,
        EmptySubscription,
    )
    .finish();

    let options = bare
        .execute(
            Request::new("mutation($input: passkeySignUpOptionsUserInput!) { passkeySignUpOptionsUser(input: $input) { clientMutationId } }")
                .variables(Variables::from_json(json!({"input": options_input()}))),
        )
        .await;
    let complete = bare
        .execute(
            Request::new("mutation($input: passkeySignUpCompleteUserInput!) { passkeySignUpCompleteUser(input: $input) { clientMutationId } }")
                .variables(Variables::from_json(json!({"input": complete_input(&json!({}))}))),
        )
        .await;

    assert_eq!(options.errors.len(), 1);
    assert_eq!(complete.errors.len(), 1);
}

#[test]
fn the_credential_is_a_collection_or_nothing() {
    assert_eq!(
        credential_of(json_to_value(json!({"a": 1}))),
        json!({"a": 1})
    );
    assert_eq!(credential_of(json_to_value(json!([1]))), json!([1]));
    for scalar in [
        Value::Null,
        Value::from(1),
        Value::from("text"),
        Value::Boolean(true),
        Value::Enum(async_graphql::Name::new("E")),
        Value::Binary(vec![1].into()),
    ] {
        assert_eq!(credential_of(scalar), json!([]));
    }
}

#[test]
fn the_types_describe_themselves_without_the_credential() {
    let input = super::PasskeySignUpCompleteUserInput {
        client_mutation_id: Some("m".to_owned()),
        challenge_id: "c".to_owned(),
        credential: shared_application::graphql::Iterable(json_to_value(json!({"secret": 1}))),
        label: None,
        remember_me: None,
    };
    let mutation = PasskeySignUpMutation;
    let text = format!("{input:?} {mutation:?}");
    assert!(
        text.contains("PasskeySignUpMutation") && !text.contains("secret"),
        "{text}"
    );
    let options = super::PasskeySignUpOptionsUserInput {
        client_mutation_id: None,
        email: "a@b.co".to_owned(),
        initials: "x".to_owned(),
        display_name: None,
    };
    assert!(format!("{options:?}").contains("a@b.co"));
}

#[test]
fn the_data_of_a_step_has_a_debug_form_without_its_secrets() {
    let options =
        super::payload::PasskeySignUpOptionsUserPayloadData::of("c".to_owned(), Value::Null);
    let complete = super::payload::PasskeySignUpCompleteUserPayloadData::of(
        "access".to_owned(),
        "refresh".to_owned(),
    );

    let shown = format!("{options:?} {complete:?}");

    assert!(shown.contains("passkeySignUpOptionsUserPayloadData"));
    assert!(shown.contains("passkeySignUpCompleteUserPayloadData"));
    assert!(!shown.contains("refresh"));
}

#[tokio::test]
async fn the_second_step_registers_the_account_in_the_language_of_the_request() {
    for locale in Locale::ALL {
        let rig = Parts::default().rig().with_challenge(context());

        let response = run_in(
            &rig,
            "passkeySignUpCompleteUser",
            &complete_input(&json!({})),
            locale,
        )
        .await;

        assert!(response.errors.is_empty(), "{:?}", response.errors);
        assert_eq!(rig.store.kept().languages, [locale]);
    }
}
