use super::{StepUpBody, two_factor_code};

#[test]
fn the_code_of_a_json_object_is_read() {
    assert_eq!(
        two_factor_code(br#"{"twoFactorCode":"123456"}"#).as_deref(),
        Some("123456")
    );
}

#[test]
fn anything_else_is_no_code() {
    for body in [
        &b""[..],
        b"not json",
        b"[]",
        b"null",
        b"{}",
        br#"{"twoFactorCode":5}"#,
        br#"{"twoFactorCode":null}"#,
        br#"{"other":"1"}"#,
    ] {
        assert_eq!(two_factor_code(body), None, "{body:?}");
    }
}

#[test]
fn the_debug_form_leaves_the_code_out() {
    let body = StepUpBody {
        two_factor_code: Some("123456".to_owned()),
    };

    let text = format!("{body:?}");

    assert!(!text.contains("123456"), "{text}");
}
