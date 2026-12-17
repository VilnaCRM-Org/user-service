use serde_json::json;
use validator::Validate as _;

use super::{NOT_BLANK_CODE, RefreshTokenBody};

fn body(value: &serde_json::Value) -> RefreshTokenBody {
    serde_json::from_value(value.clone()).unwrap()
}

#[test]
fn a_token_is_valid() {
    assert!(body(&json!({"refreshToken": "x"})).validate().is_ok());
}

#[test]
fn a_missing_or_empty_token_is_blank() {
    for value in [json!({}), json!({"refreshToken": ""})] {
        let errors = body(&value).validate().unwrap_err();

        let list = &errors.field_errors()["refresh_token"];
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].code, NOT_BLANK_CODE);
        assert_eq!(list[0].message.as_deref(), Some("not.blank"));
    }
}

#[test]
fn the_token_is_not_shown_in_the_debug_output() {
    let shown = format!("{:?}", body(&json!({"refreshToken": "secret-value"})));

    assert!(!shown.contains("secret-value"), "{shown}");
}
