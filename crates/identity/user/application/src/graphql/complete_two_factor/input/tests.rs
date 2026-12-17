use async_graphql::{EmptySubscription, InputType as _, Name, Object, Schema, Value};
use serde_json::json;

use super::CompleteTwoFactorUserInput;
use crate::graphql::UsersQuery;

struct Mutation;

#[Object]
impl Mutation {
    async fn probe(&self, input: CompleteTwoFactorUserInput) -> bool {
        drop(input);
        true
    }
}

fn value(json: serde_json::Value) -> Value {
    Value::from_json(json).unwrap()
}

fn input() -> CompleteTwoFactorUserInput {
    CompleteTwoFactorUserInput {
        client_mutation_id: Some("m".to_owned()),
        pending_session_id: "pending-value".to_owned(),
        two_factor_code: "654321".to_owned(),
    }
}

#[test]
fn the_input_has_the_name_of_the_contract() {
    assert_eq!(
        CompleteTwoFactorUserInput::type_name(),
        "completeTwoFactorUserInput"
    );
}

#[test]
fn the_schema_lists_the_three_fields_with_their_types() {
    let sdl = Schema::build(UsersQuery::default(), Mutation, EmptySubscription)
        .finish()
        .sdl();

    assert!(sdl.contains("input completeTwoFactorUserInput {"), "{sdl}");
    for line in [
        "clientMutationId: String",
        "pendingSessionId: String!",
        "twoFactorCode: String!",
    ] {
        assert!(sdl.contains(line), "{line}\n{sdl}");
    }
    assert!(sdl.contains("CompleteTwoFactors a AuthPayload."), "{sdl}");
}

#[test]
fn an_object_is_parsed_field_by_field() {
    let parsed = CompleteTwoFactorUserInput::parse(Some(value(json!({
        "clientMutationId": "m",
        "pendingSessionId": "pending-value",
        "twoFactorCode": "654321",
    }))))
    .unwrap();

    assert_eq!(parsed, input());
}

#[test]
fn the_client_mutation_id_may_be_missing() {
    let parsed = CompleteTwoFactorUserInput::parse(Some(value(
        json!({"pendingSessionId": "p", "twoFactorCode": "123456"}),
    )))
    .unwrap();

    assert_eq!(parsed.client_mutation_id, None);
}

#[test]
fn a_value_that_is_not_an_object_is_refused() {
    assert!(CompleteTwoFactorUserInput::parse(Some(Value::from("text"))).is_err());
    assert!(CompleteTwoFactorUserInput::parse(None).is_err());
}

#[test]
fn a_missing_or_mistyped_field_is_refused() {
    for given in [
        json!({"twoFactorCode": "123456"}),
        json!({"pendingSessionId": "p"}),
        json!({"pendingSessionId": 5, "twoFactorCode": "123456"}),
    ] {
        assert!(CompleteTwoFactorUserInput::parse(Some(value(given))).is_err());
    }
}

#[test]
fn the_value_of_an_input_lists_every_field() {
    let Value::Object(map) = input().to_value() else {
        panic!("expected an object");
    };

    assert_eq!(
        map.get(&Name::new("pendingSessionId")),
        Some(&Value::from("pending-value"))
    );
    assert_eq!(
        map.get(&Name::new("twoFactorCode")),
        Some(&Value::from("654321"))
    );
    assert_eq!(map.len(), 3);
}

#[test]
fn the_raw_value_is_the_input_itself() {
    let original = input();

    assert_eq!(original.as_raw_value(), Some(&original));
}

#[test]
fn the_body_holds_the_two_fields() {
    let body = input().into_body();

    assert_eq!(body.pending_session_id, "pending-value");
    assert_eq!(body.two_factor_code, "654321");
}

#[test]
fn the_debug_output_hides_the_code() {
    let shown = format!("{:?}", input());

    assert!(!shown.contains("654321") && !shown.contains("pending-value"));
}
