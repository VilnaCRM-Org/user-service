use shared_domain::{Classified as _, ErrorClass};

use super::PasswordAlreadySet;

#[test]
fn carries_the_php_message_code_and_template() {
    assert_eq!(PasswordAlreadySet.to_string(), "Password is already set");
    assert_eq!(PasswordAlreadySet::CODE, "PASSWORD_ALREADY_SET");
    assert_eq!(
        PasswordAlreadySet::TRANSLATION_TEMPLATE,
        "error.password-already-set"
    );
}

#[test]
fn is_a_conflict() {
    assert_eq!(PasswordAlreadySet.class(), ErrorClass::Conflict);
}
