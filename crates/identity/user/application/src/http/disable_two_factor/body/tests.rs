use validator::Validate as _;

use super::DisableTwoFactorBody;
use crate::http::two_factor::rules::{NOT_BLANK_CODE, REGEX_CODE};

fn body(code: &str) -> DisableTwoFactorBody {
    DisableTwoFactorBody {
        two_factor_code: code.to_owned(),
    }
}

fn codes(code: &str) -> Vec<String> {
    body(code).validate().err().map_or_else(Vec::new, |errors| {
        errors.field_errors()["two_factor_code"]
            .iter()
            .map(|error| error.code.to_string())
            .collect()
    })
}

#[test]
fn a_totp_code_and_a_recovery_code_are_valid() {
    assert!(body("123456").validate().is_ok());
    assert!(body("AbC1-2dEf").validate().is_ok());
}

#[test]
fn a_blank_code_breaks_only_not_blank() {
    assert_eq!(codes(""), [NOT_BLANK_CODE]);
}

#[test]
fn another_shape_breaks_the_pattern() {
    for code in ["12345", "abcdef", "AAAA0001", "AAAA-00001"] {
        assert_eq!(codes(code), [REGEX_CODE], "{code}");
    }
}

#[test]
fn the_body_is_read_from_camel_case_and_defaults_to_blank() {
    let given: DisableTwoFactorBody =
        serde_json::from_str("{\"twoFactorCode\":\"123456\"}").unwrap();
    let missing: DisableTwoFactorBody = serde_json::from_str("{}").unwrap();

    assert_eq!(given.two_factor_code, "123456");
    assert_eq!(missing.two_factor_code, "");
}

#[test]
fn the_debug_form_hides_the_code() {
    assert!(!format!("{:?}", body("123456")).contains("123456"));
}
