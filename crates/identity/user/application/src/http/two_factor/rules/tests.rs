use super::{NOT_BLANK_CODE, REGEX_CODE, not_blank, totp_code, totp_or_recovery_code};

#[test]
fn a_blank_value_breaks_not_blank_and_nothing_else_does() {
    assert_eq!(not_blank("").unwrap_err().code, NOT_BLANK_CODE);
    assert!(not_blank("x").is_ok());
}

#[test]
fn the_message_of_a_blank_value_is_its_key() {
    assert_eq!(
        not_blank("").unwrap_err().message.as_deref(),
        Some("not.blank")
    );
}

#[test]
fn a_totp_code_is_six_digits_or_blank() {
    assert!(totp_code("").is_ok());
    assert!(totp_code("012345").is_ok());
    for value in ["12345", "1234567", "12345a", "AAAA-0001"] {
        let error = totp_code(value).unwrap_err();
        assert_eq!(error.code, REGEX_CODE);
        assert_eq!(error.message.as_deref(), Some("two.factor.code.invalid"));
    }
}

#[test]
fn disabling_also_takes_a_recovery_code() {
    for value in ["", "012345", "AAAA-0001", "ab12-CD34"] {
        assert!(totp_or_recovery_code(value).is_ok(), "{value}");
    }
    for value in ["12345", "AAAA0001", "AAAA-00011", "AAAA-000!"] {
        assert_eq!(
            totp_or_recovery_code(value).unwrap_err().code,
            REGEX_CODE,
            "{value}"
        );
    }
}
