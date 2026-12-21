use rstest::rstest;

use super::{CipherError, HashingFailed};

#[test]
fn a_hashing_failure_names_its_reason() {
    let error = HashingFailed {
        reason: "worker stopped".to_owned(),
    };

    assert_eq!(error.to_string(), "hashing failed: worker stopped");
}

#[test]
fn a_busy_hasher_is_told_apart_from_a_failed_one() {
    let busy = HashingFailed::busy();
    let failed = HashingFailed {
        reason: "worker stopped".to_owned(),
    };

    assert!(busy.is_busy());
    assert!(!failed.is_busy());
    assert_eq!(
        busy.to_string(),
        "hashing failed: too many hashes are waiting"
    );
}

#[rstest]
#[case(CipherError::InvalidKey, "the encryption key is invalid")]
#[case(CipherError::MalformedPayload, "the encrypted payload is malformed")]
#[case(
    CipherError::UnknownKeyId,
    "the encrypted payload belongs to another key"
)]
#[case(CipherError::EncryptionFailed, "the secret could not be encrypted")]
#[case(CipherError::DecryptionFailed, "the secret could not be decrypted")]
fn a_cipher_error_has_a_fixed_message_without_secrets(
    #[case] error: CipherError,
    #[case] message: &str,
) {
    assert_eq!(error.to_string(), message);
}
