use async_graphql::{EmptySubscription, InputType as _, Name, Object, Schema, Value};
use serde_json::json;

use super::SignInUserInput;
use crate::graphql::UsersQuery;

struct Mutation;

#[Object]
impl Mutation {
    async fn probe(&self, input: SignInUserInput) -> bool {
        drop(input);
        true
    }
}

fn value(json: serde_json::Value) -> Value {
    Value::from_json(json).unwrap()
}

fn input(remember_me: Option<bool>) -> SignInUserInput {
    SignInUserInput {
        client_mutation_id: Some("m".to_owned()),
        email: "a@b.co".to_owned(),
        password: "secret".to_owned(),
        remember_me,
    }
}

#[test]
fn the_input_has_the_name_of_the_contract() {
    assert_eq!(SignInUserInput::type_name(), "signInUserInput");
}

#[test]
fn the_schema_lists_the_four_fields_with_their_types() {
    let sdl = Schema::build(UsersQuery::default(), Mutation, EmptySubscription)
        .finish()
        .sdl();

    assert!(sdl.contains("input signInUserInput {"), "{sdl}");
    for line in [
        "clientMutationId: String",
        "email: String!",
        "password: String!",
        "rememberMe: Boolean",
    ] {
        assert!(sdl.contains(line), "{line}\n{sdl}");
    }
    assert!(sdl.contains("SignIns a AuthPayload."), "{sdl}");
}

#[test]
fn an_object_is_parsed_field_by_field() {
    let parsed = SignInUserInput::parse(Some(value(json!({
        "clientMutationId": "m", "email": "a@b.co", "password": "secret", "rememberMe": true
    }))))
    .unwrap();

    assert_eq!(parsed, input(Some(true)));
}

#[test]
fn the_optional_fields_may_be_missing() {
    let parsed = SignInUserInput::parse(Some(value(
        json!({"email": "a@b.co", "password": "secret"}),
    )))
    .unwrap();

    assert_eq!(parsed.client_mutation_id, None);
    assert_eq!(parsed.remember_me, None);
}

#[test]
fn a_value_that_is_not_an_object_is_refused() {
    assert!(SignInUserInput::parse(Some(Value::from("text"))).is_err());
    assert!(SignInUserInput::parse(None).is_err());
}

#[test]
fn a_missing_required_field_is_refused() {
    assert!(SignInUserInput::parse(Some(value(json!({"email": "a@b.co"})))).is_err());
}

#[test]
fn a_field_of_the_wrong_type_is_refused() {
    let wrong = json!({"email": "a@b.co", "password": "x", "rememberMe": "yes"});

    assert!(SignInUserInput::parse(Some(value(wrong))).is_err());
}

#[test]
fn the_value_of_an_input_lists_every_field() {
    let Value::Object(map) = input(Some(false)).to_value() else {
        panic!("expected an object");
    };

    assert_eq!(map.get(&Name::new("email")), Some(&Value::from("a@b.co")));
    assert_eq!(map.get(&Name::new("rememberMe")), Some(&Value::from(false)));
    assert_eq!(map.len(), 4);
}

#[test]
fn the_raw_value_is_the_input_itself() {
    let original = input(None);

    assert_eq!(original.as_raw_value(), Some(&original));
}

#[test]
fn the_body_defaults_remember_me_to_false() {
    let body = input(None).into_body();

    assert!(!body.remember_me);
    assert_eq!(body.email, "a@b.co");
    assert!(input(Some(true)).into_body().remember_me);
}

#[test]
fn the_debug_output_hides_the_credentials() {
    let shown = format!("{:?}", input(None));

    assert!(!shown.contains("secret"));
    assert!(!shown.contains("a@b.co"));
}
