use shared_domain::{Classified as _, ErrorClass};

use super::PasskeySignUpStoreError;

#[test]
fn a_taken_address_or_credential_is_a_conflict_and_a_failing_store_is_transient() {
    assert_eq!(
        PasskeySignUpStoreError::DuplicateEmail.class(),
        ErrorClass::Conflict
    );
    assert_eq!(
        PasskeySignUpStoreError::DuplicateCredential.class(),
        ErrorClass::Conflict
    );
    assert_eq!(
        PasskeySignUpStoreError::Unavailable.class(),
        ErrorClass::Transient
    );
}

#[test]
fn the_messages_are_the_ones_of_the_php_conflicts() {
    assert_eq!(
        PasskeySignUpStoreError::DuplicateEmail.to_string(),
        "Email is already registered."
    );
    assert_eq!(
        PasskeySignUpStoreError::DuplicateCredential.to_string(),
        "Passkey credential is already registered."
    );
}
