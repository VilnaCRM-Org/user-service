use async_graphql::{EmptySubscription, InputType as _, Name, Object, Schema, Value};
use serde_json::json;

use super::SignOutAllUserInput;
use crate::graphql::UsersQuery;

struct Mutation;

#[Object]
impl Mutation {
    async fn probe(&self, input: SignOutAllUserInput) -> bool {
        drop(input);
        true
    }
}

fn value(json: serde_json::Value) -> Value {
    Value::from_json(json).unwrap()
}

#[test]
fn the_input_has_the_name_of_the_contract() {
    assert_eq!(SignOutAllUserInput::type_name(), "signOutAllUserInput");
}

#[test]
fn the_schema_lists_the_one_optional_field_with_the_description() {
    let sdl = Schema::build(UsersQuery::default(), Mutation, EmptySubscription)
        .finish()
        .sdl();

    assert!(sdl.contains("input signOutAllUserInput {"), "{sdl}");
    assert!(sdl.contains("clientMutationId: String"), "{sdl}");
    assert!(sdl.contains("SignOutAlls a AuthPayload."), "{sdl}");
}

#[test]
fn an_object_is_parsed_and_the_client_mutation_id_may_be_missing() {
    let with = SignOutAllUserInput::parse(Some(value(json!({"clientMutationId": "m"})))).unwrap();
    let without = SignOutAllUserInput::parse(Some(value(json!({})))).unwrap();

    assert_eq!(with.client_mutation_id.as_deref(), Some("m"));
    assert_eq!(without.client_mutation_id, None);
}

#[test]
fn a_value_that_is_not_an_object_is_refused() {
    assert!(SignOutAllUserInput::parse(Some(value(json!("m")))).is_err());
    assert!(SignOutAllUserInput::parse(None).is_err());
}

#[test]
fn a_member_of_the_wrong_type_is_refused() {
    assert!(SignOutAllUserInput::parse(Some(value(json!({"clientMutationId": 5})))).is_err());
}

#[test]
fn the_input_writes_itself_back_as_an_object() {
    let input = SignOutAllUserInput {
        client_mutation_id: Some("m".to_owned()),
    };

    let written = input.to_value();

    let Value::Object(object) = written else {
        panic!("an object expected");
    };
    assert_eq!(
        object.get(&Name::new("clientMutationId")),
        Some(&Value::String("m".to_owned()))
    );
    assert_eq!(input.as_raw_value(), Some(&input));
}
