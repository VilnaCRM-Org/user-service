use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema, Variables};
use serde_json::{Value as Json, json};
use shared_application::http::ClientDetails;
use test_support::users::InMemoryUsers;
use user_domain::passkey::PasskeyError;

use super::{
    COMPLETE_ID, COMPLETE_IRI, OPTIONS_ID, OPTIONS_IRI, PasskeySignInMutation,
    PasskeySignInOptionsUserInput,
};
use crate::command::passkey_sign_in::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, FakeVerifier, Parts, Rig, context, user,
};
use crate::graphql::UsersQuery;

const FIELDS: &str = "clientMutationId user { id _id success twoFactorEnabled accessToken refreshToken pendingSessionId challengeId publicKey credentialId otpauthUri secret recoveryCodes recoveryCodesRemaining warning }";

fn schema(rig: &Rig) -> Schema<UsersQuery, PasskeySignInMutation, EmptySubscription> {
    Schema::build(
        UsersQuery::default(),
        PasskeySignInMutation,
        EmptySubscription,
    )
    .data(Arc::new(rig.handler.clone()))
    .finish()
}

async fn run(rig: &Rig, mutation: &str, input: &Json) -> Response {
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
                .data(client),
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
    json!({"clientMutationId": "m1", "email": "ann@example.com", "rememberMe": true})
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

    let response = run(&rig, "passkeySignInOptionsUser", &options_input()).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let payload = &data(&response)["passkeySignInOptionsUser"];
    assert_eq!(payload["clientMutationId"], "m1");
    let user = &payload["user"];
    assert_eq!(user["id"], OPTIONS_IRI);
    assert_eq!(user["_id"], OPTIONS_ID);
    assert_eq!(user["success"], true);
    assert_eq!(user["challengeId"], rig.challenges.only().id);
    assert_eq!(user["publicKey"]["challenge"], "Y2hhbGxlbmdl");
    assert_eq!(user["recoveryCodes"], json!([]));
    assert_eq!(user["accessToken"], Json::Null);
    assert!(rig.challenges.only().context.remember_me);
}

#[tokio::test]
async fn the_first_step_reports_broken_input_and_a_failing_verifier() {
    let rig = Parts::default().rig();
    let broken = run(&rig, "passkeySignInOptionsUser", &json!({"email": ""})).await;
    let failing = run(
        &Parts {
            verifier: FakeVerifier {
                start_error: Some(PasskeyError::Internal),
                ..FakeVerifier::default()
            },
            ..Parts::default()
        }
        .rig(),
        "passkeySignInOptionsUser",
        &options_input(),
    )
    .await;

    assert_eq!(error(&broken)["extensions"]["status"], 422);
    assert_eq!(error(&failing)["extensions"]["status"], 500);
}

#[tokio::test]
async fn the_second_step_answers_the_tokens_in_the_payload() {
    let rig = Parts::default().rig().with_challenge(context(false));

    let response = run(
        &rig,
        "passkeySignInCompleteUser",
        &complete_input(&json!({})),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let payload = &data(&response)["passkeySignInCompleteUser"];
    assert_eq!(payload["clientMutationId"], "m2");
    let user = &payload["user"];
    assert_eq!(user["id"], COMPLETE_IRI);
    assert_eq!(user["_id"], COMPLETE_ID);
    assert_eq!(user["twoFactorEnabled"], false);
    assert_ne!(user["accessToken"].as_str().unwrap(), "");
    assert_ne!(user["refreshToken"].as_str().unwrap(), "");
    assert_eq!(user["pendingSessionId"], Json::Null);
    let sessions = rig.sessions.sessions.lock().unwrap().clone();
    assert_eq!(sessions[0].ip_address, "203.0.113.9");
    assert_eq!(sessions[0].user_agent, "graphql-tests");
}

#[tokio::test]
async fn the_second_step_of_an_account_with_two_factor_answers_the_pending_step_without_tokens() {
    let rig = Parts {
        users: InMemoryUsers::new().with(user(true)),
        ..Parts::default()
    }
    .rig()
    .with_challenge(context(false));

    let response = run(
        &rig,
        "passkeySignInCompleteUser",
        &complete_input(&json!({})),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let user = &data(&response)["passkeySignInCompleteUser"]["user"];
    assert_eq!(user["twoFactorEnabled"], true);
    assert_eq!(user["accessToken"], Json::Null);
    assert_eq!(user["refreshToken"], Json::Null);
    assert_eq!(
        user["pendingSessionId"].as_str().unwrap(),
        rig.sessions.pending.lock().unwrap()[0].id
    );
}

#[tokio::test]
async fn the_second_step_reports_what_the_domain_refuses() {
    let unknown = run(
        &Parts::default().rig(),
        "passkeySignInCompleteUser",
        &complete_input(&json!({})),
    )
    .await;
    let rejected = run(
        &Parts {
            verifier: FakeVerifier {
                assertion: Err(PasskeyError::Rejected),
                ..FakeVerifier::default()
            },
            ..Parts::default()
        }
        .rig()
        .with_challenge(context(false)),
        "passkeySignInCompleteUser",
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
    assert!(
        error(&rejected)
            .to_string()
            .contains("Invalid passkey credential.")
    );
}

#[tokio::test]
async fn the_second_step_reports_broken_input_and_a_credential_that_is_no_collection() {
    let rig = Parts::default().rig().with_challenge(context(false));

    let blank = run(
        &rig,
        "passkeySignInCompleteUser",
        &complete_input(&json!({"challengeId": ""})),
    )
    .await;
    let scalar = run(
        &rig,
        "passkeySignInCompleteUser",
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
        PasskeySignInMutation,
        EmptySubscription,
    )
    .finish();

    let options = bare
        .execute(
            Request::new("mutation($input: passkeySignInOptionsUserInput!) { passkeySignInOptionsUser(input: $input) { clientMutationId } }")
                .variables(Variables::from_json(json!({"input": options_input()}))),
        )
        .await;
    let complete = bare
        .execute(
            Request::new("mutation($input: passkeySignInCompleteUserInput!) { passkeySignInCompleteUser(input: $input) { clientMutationId } }")
                .variables(Variables::from_json(json!({"input": complete_input(&json!({}))}))),
        )
        .await;

    assert_eq!(options.errors.len(), 1);
    assert_eq!(complete.errors.len(), 1);
}

#[test]
fn the_types_describe_themselves_without_the_credential() {
    let input = super::PasskeySignInCompleteUserInput {
        client_mutation_id: Some("m".to_owned()),
        challenge_id: "c".to_owned(),
        credential: shared_application::graphql::Iterable(
            async_graphql::Value::from_json(json!({"secret": 1})).unwrap(),
        ),
    };
    let mutation = PasskeySignInMutation;
    let text = format!("{input:?} {mutation:?}");
    assert!(
        text.contains("PasskeySignInMutation") && !text.contains("secret"),
        "{text}"
    );
    let options = PasskeySignInOptionsUserInput {
        client_mutation_id: None,
        email: "a@b.co".to_owned(),
        remember_me: None,
    };
    assert!(format!("{options:?}").contains("a@b.co"));
}
