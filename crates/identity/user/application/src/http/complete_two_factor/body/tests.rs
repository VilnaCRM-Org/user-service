use serde_json::json;
use validator::Validate as _;

use super::CompleteTwoFactorBody;
use crate::http::two_factor::rules::{NOT_BLANK_CODE, REGEX_CODE};

fn body(value: &serde_json::Value) -> CompleteTwoFactorBody {
    serde_json::from_value(value.clone()).unwrap()
}

#[test]
fn a_totp_code_and_a_recovery_code_are_valid() {
    for code in ["123456", "ab12-CD34"] {
        let value = json!({"pendingSessionId": "p", "twoFactorCode": code});

        assert!(body(&value).validate().is_ok(), "{code}");
    }
}

#[test]
fn a_missing_or_empty_field_is_blank() {
    for (value, field) in [
        (json!({"twoFactorCode": "123456"}), "pending_session_id"),
        (
            json!({"pendingSessionId": "", "twoFactorCode": "123456"}),
            "pending_session_id",
        ),
        (json!({"pendingSessionId": "p"}), "two_factor_code"),
        (
            json!({"pendingSessionId": "p", "twoFactorCode": ""}),
            "two_factor_code",
        ),
    ] {
        let errors = body(&value).validate().unwrap_err();

        let list = &errors.field_errors()[field];
        assert_eq!(list.len(), 1, "{value}");
        assert_eq!(list[0].code, NOT_BLANK_CODE);
        assert_eq!(list[0].message.as_deref(), Some("not.blank"));
    }
}

#[test]
fn a_code_of_another_shape_breaks_the_pattern() {
    let value = json!({"pendingSessionId": "p", "twoFactorCode": "not-valid"});

    let errors = body(&value).validate().unwrap_err();

    let list = &errors.field_errors()["two_factor_code"];
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].code, REGEX_CODE);
    assert_eq!(list[0].message.as_deref(), Some("two.factor.code.invalid"));
}

#[test]
fn the_code_is_not_shown_in_the_debug_output() {
    let value = json!({"pendingSessionId": "pending-value", "twoFactorCode": "654321"});

    let shown = format!("{:?}", body(&value));

    assert!(
        !shown.contains("pending-value") && !shown.contains("654321"),
        "{shown}"
    );
}
