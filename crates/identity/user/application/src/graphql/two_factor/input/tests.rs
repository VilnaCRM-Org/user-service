use async_graphql::{EmptySubscription, InputType as _, Name, Object, Schema, Value};
use serde_json::json;

use super::{
    ConfirmTwoFactorUserInput, DisableTwoFactorUserInput, RegenerateRecoveryCodesUserInput,
    SetupTwoFactorUserInput,
};
use crate::graphql::UsersQuery;

struct Mutation;

#[Object]
impl Mutation {
    async fn setup(&self, input: SetupTwoFactorUserInput) -> bool {
        drop(input);
        true
    }

    async fn confirm(&self, input: ConfirmTwoFactorUserInput) -> bool {
        drop(input);
        true
    }

    async fn disable(&self, input: DisableTwoFactorUserInput) -> bool {
        drop(input);
        true
    }

    async fn regenerate(&self, input: RegenerateRecoveryCodesUserInput) -> bool {
        drop(input);
        true
    }
}

fn value(json: serde_json::Value) -> Value {
    Value::from_json(json).unwrap()
}

fn sdl() -> String {
    Schema::build(UsersQuery::default(), Mutation, EmptySubscription)
        .finish()
        .sdl()
}

#[test]
fn the_inputs_have_the_names_of_the_contract() {
    assert_eq!(
        SetupTwoFactorUserInput::type_name(),
        "setupTwoFactorUserInput"
    );
    assert_eq!(
        ConfirmTwoFactorUserInput::type_name(),
        "confirmTwoFactorUserInput"
    );
    assert_eq!(
        DisableTwoFactorUserInput::type_name(),
        "disableTwoFactorUserInput"
    );
    assert_eq!(
        RegenerateRecoveryCodesUserInput::type_name(),
        "regenerateRecoveryCodesUserInput"
    );
}

#[test]
fn the_schema_lists_the_fields_with_their_types_and_descriptions() {
    let sdl = sdl();

    for (name, description, with_code) in [
        (
            "setupTwoFactorUserInput",
            "SetupTwoFactors a AuthPayload.",
            false,
        ),
        (
            "confirmTwoFactorUserInput",
            "ConfirmTwoFactors a AuthPayload.",
            true,
        ),
        (
            "disableTwoFactorUserInput",
            "DisableTwoFactors a AuthPayload.",
            true,
        ),
        (
            "regenerateRecoveryCodesUserInput",
            "RegenerateRecoveryCodess a AuthPayload.",
            false,
        ),
    ] {
        let block = sdl
            .split("\n\n")
            .find(|block| block.contains(&format!("input {name} {{")))
            .unwrap_or_else(|| panic!("{name}\n{sdl}"));
        assert!(block.contains("clientMutationId: String\n"), "{block}");
        assert_eq!(
            block.contains("twoFactorCode: String!"),
            with_code,
            "{block}"
        );
        assert!(block.contains(description), "{name}");
    }
}

#[test]
fn an_object_is_parsed_field_by_field() {
    let setup =
        SetupTwoFactorUserInput::parse(Some(value(json!({"clientMutationId": "m"})))).unwrap();
    let confirm = ConfirmTwoFactorUserInput::parse(Some(value(
        json!({"clientMutationId": "m", "twoFactorCode": "123456"}),
    )))
    .unwrap();
    let disable =
        DisableTwoFactorUserInput::parse(Some(value(json!({"twoFactorCode": "123456"})))).unwrap();
    let regenerate = RegenerateRecoveryCodesUserInput::parse(Some(value(json!({})))).unwrap();

    assert_eq!(setup.client_mutation_id.as_deref(), Some("m"));
    assert_eq!(confirm.two_factor_code, "123456");
    assert_eq!(disable.client_mutation_id, None);
    assert_eq!(regenerate.client_mutation_id, None);
}

#[test]
fn a_value_that_is_not_an_object_is_refused() {
    assert!(SetupTwoFactorUserInput::parse(Some(Value::from("text"))).is_err());
    assert!(ConfirmTwoFactorUserInput::parse(None).is_err());
}

#[test]
fn a_missing_code_or_a_field_of_the_wrong_type_is_refused() {
    assert!(ConfirmTwoFactorUserInput::parse(Some(value(json!({})))).is_err());
    assert!(DisableTwoFactorUserInput::parse(Some(value(json!({"twoFactorCode": 1})))).is_err());
    assert!(SetupTwoFactorUserInput::parse(Some(value(json!({"clientMutationId": 1})))).is_err());
}

#[test]
fn the_value_of_an_input_lists_every_field() {
    let confirm = ConfirmTwoFactorUserInput {
        client_mutation_id: Some("m".to_owned()),
        two_factor_code: "123456".to_owned(),
    };
    let setup = SetupTwoFactorUserInput {
        client_mutation_id: None,
    };

    let Value::Object(with_code) = confirm.to_value() else {
        panic!("expected an object");
    };
    let Value::Object(without) = setup.to_value() else {
        panic!("expected an object");
    };

    assert_eq!(
        with_code.get(&Name::new("twoFactorCode")),
        Some(&Value::from("123456"))
    );
    assert_eq!(with_code.len(), 2);
    assert_eq!(without.len(), 1);
}

#[test]
fn the_raw_value_is_the_input_itself() {
    let original = SetupTwoFactorUserInput {
        client_mutation_id: None,
    };

    assert_eq!(original.as_raw_value(), Some(&original));
}

#[test]
fn the_debug_output_hides_the_code() {
    let input = DisableTwoFactorUserInput {
        client_mutation_id: Some("m".to_owned()),
        two_factor_code: "123456".to_owned(),
    };

    assert!(!format!("{input:?}").contains("123456"));
}
