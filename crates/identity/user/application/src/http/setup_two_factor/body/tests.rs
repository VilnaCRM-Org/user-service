use super::{BODY_NOT_ACCEPTED, assert_empty_body};

#[test]
fn nothing_an_empty_object_and_whitespace_around_it_are_accepted() {
    for body in ["", "  \n", "{}", " {} ", "\t{\n}\r\n", "\0{}\u{0B}", "{ }"] {
        assert!(assert_empty_body(body.as_bytes()).is_ok(), "{body:?}");
    }
}

#[test]
fn anything_else_is_a_400() {
    for body in [
        "null",
        " null ",
        "{\"a\":1}",
        "[]",
        "0",
        "\"\"",
        "not json",
        "{",
    ] {
        let problem = assert_empty_body(body.as_bytes()).unwrap_err();

        assert_eq!(problem.status, 400, "{body:?}");
        assert_eq!(problem.detail.as_deref(), Some(BODY_NOT_ACCEPTED));
    }
}

#[test]
fn bytes_that_are_not_text_are_a_400() {
    assert_eq!(assert_empty_body(&[0xff, 0xfe]).unwrap_err().status, 400);
}
