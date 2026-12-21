use async_graphql::{EmptySubscription, ID, InputType as _, Name, Object, Schema, Value};
use serde_json::json;

use super::DeleteUserInput;
use crate::graphql::UsersQuery;

struct Mutation;

#[Object]
impl Mutation {
    async fn probe(&self, input: DeleteUserInput) -> bool {
        drop(input);
        true
    }
}

fn value(json: serde_json::Value) -> Value {
    Value::from_json(json).unwrap()
}

fn input() -> DeleteUserInput {
    DeleteUserInput {
        id: ID::from("/api/users/abc"),
        client_mutation_id: Some("m".to_owned()),
        two_factor_code: Some("123456".to_owned()),
    }
}

#[test]
fn the_input_has_the_name_of_the_contract() {
    assert_eq!(DeleteUserInput::type_name(), "deleteUserInput");
}

#[test]
fn the_schema_lists_the_three_fields_with_their_types() {
    let sdl = Schema::build(UsersQuery::default(), Mutation, EmptySubscription)
        .finish()
        .sdl();

    assert!(sdl.contains("input deleteUserInput {"), "{sdl}");
    for line in [
        "id: ID!",
        "clientMutationId: String",
        "twoFactorCode: String",
    ] {
        assert!(sdl.contains(line), "{line}\n{sdl}");
    }
    assert!(sdl.contains("Deletes a User."), "{sdl}");
}

#[test]
fn an_object_is_parsed_field_by_field() {
    let parsed = DeleteUserInput::parse(Some(value(
        json!({"id": "/api/users/abc", "clientMutationId": "m", "twoFactorCode": "123456"}),
    )))
    .unwrap();

    assert_eq!(parsed, input());
}

#[test]
fn the_client_mutation_id_and_the_code_may_be_missing() {
    let parsed = DeleteUserInput::parse(Some(value(json!({"id": "/api/users/abc"})))).unwrap();

    assert_eq!(parsed.client_mutation_id, None);
    assert_eq!(parsed.two_factor_code, None);
}

#[test]
fn a_value_that_is_not_an_object_is_refused() {
    assert!(DeleteUserInput::parse(Some(Value::from("text"))).is_err());
    assert!(DeleteUserInput::parse(None).is_err());
}

#[test]
fn a_missing_id_and_a_field_of_the_wrong_type_are_refused() {
    assert!(DeleteUserInput::parse(Some(value(json!({"clientMutationId": "m"})))).is_err());
    assert!(
        DeleteUserInput::parse(Some(value(json!({"id": "x", "clientMutationId": 5})))).is_err()
    );
}

#[test]
fn the_value_of_an_input_lists_every_field() {
    let Value::Object(map) = input().to_value() else {
        panic!("expected an object");
    };

    assert_eq!(
        map.get(&Name::new("id")),
        Some(&Value::from("/api/users/abc"))
    );
    assert_eq!(map.len(), 3);
}

#[test]
fn the_raw_value_is_the_input_itself() {
    let original = input();

    assert_eq!(original.as_raw_value(), Some(&original));
}

#[test]
fn the_debug_form_leaves_the_code_out() {
    let text = format!("{:?}", input());

    assert!(text.contains("/api/users/abc"), "{text}");
    assert!(!text.contains("123456"), "{text}");
}
