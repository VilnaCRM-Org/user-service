use serde_json::json;

#[test]
fn the_input_prints_without_the_password() {
    let input = super::CreateUserInput {
        client_mutation_id: None,
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        password: "Passw0rd1".to_owned(),
        accepted_privacy_version: Some("2026-12-01".to_owned()),
    };

    let printed = format!("{input:?}");

    assert!(printed.contains("a@example.com"));
    assert!(!printed.contains("Passw0rd1"));
}

#[test]
fn the_input_is_an_object_of_its_five_fields() {
    use async_graphql::InputType as _;
    use async_graphql::Value;

    let input = super::CreateUserInput {
        client_mutation_id: Some("7".to_owned()),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        password: "Passw0rd1".to_owned(),
        accepted_privacy_version: Some("2026-12-01".to_owned()),
    };

    let Value::Object(fields) = input.to_value() else {
        panic!("an input object is an object");
    };

    assert_eq!(fields.len(), 5);
}

#[test]
fn the_input_is_parsed_from_a_value_and_refused_from_anything_else() {
    use async_graphql::{InputType as _, Value};

    let object = Value::from_json(json!({
        "email": "a@example.com",
        "initials": "AB",
        "password": "Passw0rd1"
    }))
    .unwrap();

    let parsed = super::CreateUserInput::parse(Some(object)).unwrap();

    assert_eq!(parsed.email, "a@example.com");
    assert_eq!(parsed.accepted_privacy_version, None);
    assert!(super::CreateUserInput::parse(Some(Value::Boolean(true))).is_err());
}

#[test]
fn a_missing_member_is_refused_and_the_schema_names_the_input() {
    use async_graphql::registry::Registry;
    use async_graphql::{InputType as _, Value};

    let incomplete = Value::from_json(json!({"email": "a@example.com"})).unwrap();

    assert!(super::CreateUserInput::parse(Some(incomplete)).is_err());
    assert_eq!(super::CreateUserInput::type_name(), "createUserInput");
    let mut registry = Registry::default();
    assert_eq!(
        super::CreateUserInput::create_type_info(&mut registry),
        "createUserInput!"
    );
    assert!(
        super::CreateUserInput::as_raw_value(&super::CreateUserInput {
            client_mutation_id: None,
            email: String::new(),
            initials: String::new(),
            password: String::new(),
            accepted_privacy_version: None,
        })
        .is_some()
    );
}
