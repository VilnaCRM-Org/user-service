use rstest::rstest;
use serde_json::json;
use validator::Validate as _;

use super::{EMAIL_CODE, NOT_BLANK_CODE, SignInBody, TOO_LONG_CODE};

fn body(value: &serde_json::Value) -> SignInBody {
    serde_json::from_value(value.clone()).unwrap()
}

fn codes(body: &SignInBody) -> Vec<(String, String)> {
    let mut codes: Vec<(String, String)> = body.validate().err().map_or_else(Vec::new, |errors| {
        errors
            .field_errors()
            .into_iter()
            .flat_map(|(field, list)| {
                list.iter()
                    .map(move |error| (field.to_string(), error.code.to_string()))
                    .collect::<Vec<_>>()
            })
            .collect()
    });
    codes.sort();
    codes
}

#[test]
fn a_complete_body_is_valid_and_remember_me_defaults_to_false() {
    let body = body(&json!({"email": "user@example.com", "password": "x"}));

    assert!(body.validate().is_ok());
    assert!(!body.remember_me);
}

#[test]
fn remember_me_is_read_in_camel_case() {
    let body = body(&json!({"email": "user@example.com", "password": "x", "rememberMe": true}));

    assert!(body.remember_me);
}

#[test]
fn a_missing_field_is_blank() {
    let body = body(&json!({}));

    assert_eq!(
        codes(&body),
        vec![
            ("email".to_owned(), NOT_BLANK_CODE.to_owned()),
            ("password".to_owned(), NOT_BLANK_CODE.to_owned()),
        ]
    );
}

#[test]
fn a_text_that_is_not_an_address_is_not_an_email() {
    let body = body(&json!({"email": "not-an-email", "password": "x"}));

    assert_eq!(
        codes(&body),
        vec![("email".to_owned(), EMAIL_CODE.to_owned())]
    );
}

#[rstest]
#[case("email", format!("{}@example.com", "a".repeat(250)))]
#[case("password", "p".repeat(256))]
fn a_value_over_255_characters_is_too_long(#[case] field: &str, #[case] value: String) {
    let mut input = json!({"email": "user@example.com", "password": "x"});
    input[field] = json!(value);

    let found = codes(&body(&input));

    assert!(found.contains(&(field.to_owned(), TOO_LONG_CODE.to_owned())));
}

#[test]
fn the_limit_counts_characters_not_bytes() {
    let body = body(&json!({"email": "user@example.com", "password": "й".repeat(255)}));

    assert!(body.validate().is_ok());
}

#[test]
fn the_debug_output_hides_the_credentials() {
    let body = body(&json!({"email": "user@example.com", "password": "secret"}));

    let shown = format!("{body:?}");

    assert!(!shown.contains("secret"));
    assert!(!shown.contains("user@example.com"));
}
