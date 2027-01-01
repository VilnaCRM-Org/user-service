use async_graphql::{EmptySubscription, InputType as _, Name, Object, Schema, Value};
use serde_json::json;

use super::RefreshTokenUserInput;
use crate::graphql::UsersQuery;

struct Mutation;

#[Object]
impl Mutation {
    async fn probe(&self, input: RefreshTokenUserInput) -> bool {
        drop(input);
        true
    }
}

fn value(json: serde_json::Value) -> Value {
    Value::from_json(json).unwrap()
}

fn input() -> RefreshTokenUserInput {
    RefreshTokenUserInput {
        client_mutation_id: Some("m".to_owned()),
        refresh_token: "secret-token".to_owned(),
    }
}

#[test]
fn the_input_has_the_name_of_the_contract() {
    assert_eq!(RefreshTokenUserInput::type_name(), "refreshTokenUserInput");
}

#[test]
fn the_schema_lists_the_two_fields_with_their_types() {
    let sdl = Schema::build(UsersQuery::default(), Mutation, EmptySubscription)
        .finish()
        .sdl();

    assert!(sdl.contains("input refreshTokenUserInput {"), "{sdl}");
    for line in ["clientMutationId: String", "refreshToken: String!"] {
        assert!(sdl.contains(line), "{line}\n{sdl}");
    }
    assert!(sdl.contains("RefreshTokens a AuthPayload."), "{sdl}");
}

#[test]
fn an_object_is_parsed_field_by_field() {
    let parsed = RefreshTokenUserInput::parse(Some(value(
        json!({"clientMutationId": "m", "refreshToken": "secret-token"}),
    )))
    .unwrap();

    assert_eq!(parsed, input());
}

#[test]
fn the_client_mutation_id_may_be_missing() {
    let parsed = RefreshTokenUserInput::parse(Some(value(json!({"refreshToken": "x"})))).unwrap();

    assert_eq!(parsed.client_mutation_id, None);
}

#[test]
fn a_value_that_is_not_an_object_is_refused() {
    assert!(RefreshTokenUserInput::parse(Some(Value::from("text"))).is_err());
    assert!(RefreshTokenUserInput::parse(None).is_err());
}

#[test]
fn a_missing_or_mistyped_token_is_refused() {
    assert!(RefreshTokenUserInput::parse(Some(value(json!({})))).is_err());
    assert!(RefreshTokenUserInput::parse(Some(value(json!({"refreshToken": 5})))).is_err());
}

#[test]
fn the_value_of_an_input_lists_every_field() {
    let Value::Object(map) = input().to_value() else {
        panic!("expected an object");
    };

    assert_eq!(
        map.get(&Name::new("refreshToken")),
        Some(&Value::from("secret-token"))
    );
    assert_eq!(map.len(), 2);
}

#[test]
fn the_raw_value_is_the_input_itself() {
    let original = input();

    assert_eq!(original.as_raw_value(), Some(&original));
}

#[test]
fn the_parts_hold_the_token_twice_and_the_request_the_address() {
    let (body, request) = input().into_parts("203.0.113.9".to_owned());

    assert_eq!(body.refresh_token, "secret-token");
    assert_eq!(request.refresh_token, "secret-token");
    assert_eq!(request.client_address, "203.0.113.9");
}

#[test]
fn the_debug_output_hides_the_token() {
    let shown = format!("{:?}", input());

    assert!(!shown.contains("secret-token"));
}
