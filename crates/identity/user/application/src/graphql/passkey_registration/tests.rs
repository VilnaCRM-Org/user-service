use std::time::Duration;

use crate::command::two_factor::doubles::MemoryStore;
use crate::step_up::doubles::step_up;
use std::sync::Arc;

use async_graphql::{EmptySubscription, Request, Response, Schema, Value, Variables};
use serde_json::{Value as Json, json};
use shared_application::http::ClientDetails;
use user_domain::access_token::Principal;
use user_domain::passkey::PasskeyError;

use super::{
    COMPLETE_ID, COMPLETE_IRI, OPTIONS_ID, OPTIONS_IRI, PasskeyRegistrationMutation, credential_of,
    json_to_value,
};
use crate::command::passkey_registration::doubles::{
    CHALLENGE_ID, CREDENTIAL_ID, FakeVerifier, Parts, Rig, USER_ID, service, signed_in,
};
use crate::graphql::UsersQuery;

const FIELDS: &str = "clientMutationId user { id _id success twoFactorEnabled accessToken refreshToken pendingSessionId challengeId publicKey credentialId otpauthUri secret recoveryCodes recoveryCodesRemaining warning }";

fn schema(rig: &Rig) -> Schema<UsersQuery, PasskeyRegistrationMutation, EmptySubscription> {
    Schema::build(
        UsersQuery::default(),
        PasskeyRegistrationMutation,
        EmptySubscription,
    )
    .data(Arc::new(rig.handler.clone()))
    .finish()
}

async fn run(rig: &Rig, mutation: &str, input: &Json, caller: Option<Principal>) -> Response {
    let query = format!(
        "mutation($input: {mutation}Input!) {{ {mutation}(input: $input) {{ {FIELDS} }} }}"
    );
    let mut request =
        Request::new(query).variables(Variables::from_json(json!({ "input": input })));
    if let Some(principal) = caller {
        request = request.data(principal);
    }
    let client = ClientDetails {
        ip_address: "203.0.113.9".to_owned(),
        user_agent: "graphql-tests".to_owned(),
    };
    schema(rig).execute(request.data(client)).await
}

fn data(response: &Response) -> Json {
    serde_json::to_value(&response.data).unwrap()
}

fn error(response: &Response) -> Json {
    serde_json::to_value(&response.errors[0]).unwrap()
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

const OPTIONS: &str = "passkeyRegistrationOptionsUser";
const COMPLETE: &str = "passkeyRegistrationCompleteUser";

#[tokio::test]
async fn the_first_step_answers_the_options_in_the_payload() {
    let rig = Parts::default().rig();

    let response = run(
        &rig,
        OPTIONS,
        &json!({"clientMutationId": "m1"}),
        Some(signed_in(USER_ID)),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let payload = &data(&response)[OPTIONS];
    assert_eq!(payload["clientMutationId"], "m1");
    let user = &payload["user"];
    assert_eq!(user["id"], OPTIONS_IRI);
    assert_eq!(user["_id"], OPTIONS_ID);
    assert_eq!(user["success"], true);
    assert_eq!(user["challengeId"], rig.challenges.only().id);
    assert_eq!(user["publicKey"]["challenge"], "Y2hhbGxlbmdl");
    assert_eq!(user["recoveryCodes"], json!([]));
    assert_eq!(user["twoFactorEnabled"], Json::Null);
    assert_eq!(user["accessToken"], Json::Null);
}

#[tokio::test]
async fn the_first_step_refuses_an_anonymous_caller_and_one_without_the_role() {
    let rig = Parts::default().rig();

    for caller in [None, Some(service())] {
        let response = run(&rig, OPTIONS, &json!({}), caller).await;

        assert_eq!(error(&response)["message"], "Access Denied.");
        assert_eq!(error(&response)["extensions"]["status"], 403);
    }
    let unknown = run(
        &rig,
        OPTIONS,
        &json!({}),
        Some(signed_in("00000000-0000-0000-0000-000000000009")),
    )
    .await;
    assert_eq!(error(&unknown)["extensions"]["status"], 401);
    let addresses: Vec<_> = rig.audit.events().iter().map(|e| e.client_ip).collect();
    assert_eq!(addresses, [Some("203.0.113.9".parse().unwrap()); 3]);
}

#[tokio::test]
async fn the_second_step_answers_the_credential_id_in_the_payload() {
    let rig = Parts::default().rig().with_challenge(USER_ID);

    let response = run(
        &rig,
        COMPLETE,
        &complete_input(&json!({"label": "Laptop"})),
        Some(signed_in(USER_ID)),
    )
    .await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let payload = &data(&response)[COMPLETE];
    assert_eq!(payload["clientMutationId"], "m2");
    let user = &payload["user"];
    assert_eq!(user["id"], COMPLETE_IRI);
    assert_eq!(user["_id"], COMPLETE_ID);
    assert_eq!(user["credentialId"], CREDENTIAL_ID);
    assert_eq!(user["accessToken"], Json::Null);
    assert_eq!(rig.credentials.all()[0].label, "Laptop");
    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, Some("203.0.113.9".parse().unwrap()));
}

#[tokio::test]
async fn the_second_step_reports_what_the_domain_refuses() {
    let anonymous = run(
        &Parts::default().rig(),
        COMPLETE,
        &complete_input(&json!({})),
        None,
    )
    .await;
    let unknown = run(
        &Parts::default().rig(),
        COMPLETE,
        &complete_input(&json!({})),
        Some(signed_in(USER_ID)),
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
        .with_challenge(USER_ID),
        COMPLETE,
        &complete_input(&json!({})),
        Some(signed_in(USER_ID)),
    )
    .await;

    assert_eq!(error(&anonymous)["extensions"]["status"], 403);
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
    let rig = Parts::default().rig().with_challenge(USER_ID);

    let blank = run(
        &rig,
        COMPLETE,
        &complete_input(&json!({"challengeId": ""})),
        Some(signed_in(USER_ID)),
    )
    .await;
    let scalar = run(
        &rig,
        COMPLETE,
        &complete_input(&json!({"credential": "text"})),
        Some(signed_in(USER_ID)),
    )
    .await;

    assert_eq!(error(&blank)["extensions"]["status"], 422);
    assert_eq!(error(&scalar)["extensions"]["status"], 422);
}

#[tokio::test]
async fn a_schema_without_the_handler_fails_both_mutations() {
    let bare = Schema::build(
        UsersQuery::default(),
        PasskeyRegistrationMutation,
        EmptySubscription,
    )
    .finish();

    let options = bare
        .execute(Request::new(format!(
            "mutation {{ {OPTIONS}(input: {{}}) {{ clientMutationId }} }}"
        )))
        .await;
    let complete = bare
        .execute(
            Request::new(format!("mutation($input: {COMPLETE}Input!) {{ {COMPLETE}(input: $input) {{ clientMutationId }} }}"))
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
    let input = super::PasskeyRegistrationCompleteUserInput {
        client_mutation_id: Some("m".to_owned()),
        challenge_id: "c".to_owned(),
        credential: shared_application::graphql::Iterable(json_to_value(json!({"secret": 1}))),
        label: None,
    };
    let options = super::PasskeyRegistrationOptionsUserInput {
        client_mutation_id: Some("o".to_owned()),
    };
    let text = format!("{input:?} {PasskeyRegistrationMutation:?} {options:?}");
    assert!(
        text.contains("PasskeyRegistrationMutation") && !text.contains("secret"),
        "{text}"
    );
}

#[test]
fn the_data_of_a_step_has_a_debug_form() {
    let options =
        super::payload::PasskeyRegistrationOptionsUserPayloadData::of("c".to_owned(), Value::Null);
    let complete =
        super::payload::PasskeyRegistrationCompleteUserPayloadData::of("cred".to_owned());

    let shown = format!("{options:?} {complete:?}");

    assert!(shown.contains("passkeyRegistrationOptionsUserPayloadData"));
    assert!(shown.contains("passkeyRegistrationCompleteUserPayloadData"));
}

#[tokio::test]
async fn the_first_step_of_a_stale_sign_in_is_a_403_error_and_stores_nothing() {
    let rig = Parts {
        step_up: step_up(
            Some(Duration::from_secs(301)),
            MemoryStore::default(),
            false,
        ),
        ..Parts::default()
    }
    .rig();

    let response = run(&rig, OPTIONS, &json!({}), Some(signed_in(USER_ID))).await;

    assert_eq!(error(&response)["extensions"]["status"], 403);
    assert_eq!(error(&response)["message"], "Re-authentication required.");
    assert_eq!(rig.challenges.len(), 0);
}
