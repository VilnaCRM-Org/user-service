use aes_gcm::aead::{Aead as _, KeyInit as _};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rstest::rstest;
use user_domain::credential::{CipherError, SecretCipher as _};

use super::AesGcmSecretCipher;

const KEY_A: [u8; 32] = [7; 32];
const KEY_B: [u8; 32] = [9; 32];

fn cipher(key_id: &str, key: [u8; 32]) -> AesGcmSecretCipher {
    AesGcmSecretCipher::new(key_id, &STANDARD.encode(key)).unwrap()
}

/// A payload built by hand from the documented layout, with a fixed IV.
fn payload(key_id: &str, key: [u8; 32], iv: [u8; 12], plaintext: &[u8]) -> String {
    let sealed = Aes256Gcm::new_from_slice(&key)
        .unwrap()
        .encrypt(&Nonce::try_from(iv.as_slice()).unwrap(), plaintext)
        .unwrap();
    let (ciphertext, tag) = sealed.split_at(sealed.len().checked_sub(16).unwrap());
    let raw = [iv.as_slice(), tag, ciphertext].concat();
    format!("{key_id}:{}", STANDARD.encode(raw))
}

#[test]
fn encrypts_to_the_key_id_and_base64_of_iv_tag_and_ciphertext() {
    let cipher = cipher("k1", KEY_A);

    let output = cipher.encrypt("JBSWY3DPEHPK3PXP").unwrap();

    let (key_id, encoded) = output.split_once(':').unwrap();
    assert_eq!(key_id, "k1");
    assert_eq!(
        STANDARD.decode(encoded).unwrap().len(),
        12 + 16 + "JBSWY3DPEHPK3PXP".len()
    );
}

#[test]
fn decrypts_what_it_encrypted() {
    let cipher = cipher("k1", KEY_A);

    let output = cipher.encrypt("JBSWY3DPEHPK3PXP").unwrap();

    assert_eq!(cipher.decrypt(&output).unwrap(), "JBSWY3DPEHPK3PXP");
}

#[test]
fn every_encryption_uses_a_fresh_iv() {
    let cipher = cipher("k1", KEY_A);

    assert_ne!(
        cipher.encrypt("same").unwrap(),
        cipher.encrypt("same").unwrap()
    );
}

#[test]
fn reads_a_payload_laid_out_as_iv_tag_ciphertext() {
    let cipher = cipher("k1", KEY_A);

    let built = payload("k1", KEY_A, [3; 12], b"secret");

    assert_eq!(cipher.decrypt(&built).unwrap(), "secret");
}

/// Written by `TwoFactorSecretEncryptor::encrypt` of the PHP service (`legacy/php`) with
/// `TWO_FACTOR_ENCRYPTION_KEY` of its `.env.test`.
const PHP_KEY: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";
const PHP_PAYLOAD: &str = "3FiihrX6roZikLUocWGx3UdhVQfHMIcg+oydK4YCpTu5vpIH2TTN4OvQrZ0=";

#[test]
fn reads_a_payload_that_the_php_service_wrote() {
    let cipher = AesGcmSecretCipher::new("v1", PHP_KEY).unwrap();

    assert_eq!(cipher.decrypt(PHP_PAYLOAD).unwrap(), "JBSWY3DPEHPK3PXP");
}

#[test]
fn a_php_payload_under_another_key_fails_to_decrypt() {
    let cipher = cipher("v1", KEY_B);

    assert_eq!(
        cipher.decrypt(PHP_PAYLOAD),
        Err(CipherError::DecryptionFailed)
    );
}

#[test]
fn keeps_writing_the_identified_form() {
    let cipher = AesGcmSecretCipher::new("v1", PHP_KEY).unwrap();

    assert!(
        cipher
            .encrypt("JBSWY3DPEHPK3PXP")
            .unwrap()
            .starts_with("v1:")
    );
}

#[test]
fn refuses_a_payload_of_another_key_id() {
    let other = cipher("k2", KEY_A);
    let output = cipher("k1", KEY_A).encrypt("secret").unwrap();

    assert_eq!(other.decrypt(&output), Err(CipherError::UnknownKeyId));
}

#[test]
fn fails_to_decrypt_under_another_key_with_the_same_id() {
    let other = cipher("k1", KEY_B);
    let output = cipher("k1", KEY_A).encrypt("secret").unwrap();

    assert_eq!(other.decrypt(&output), Err(CipherError::DecryptionFailed));
}

#[test]
fn fails_on_a_changed_payload() {
    let cipher = cipher("k1", KEY_A);
    let output = cipher.encrypt("secret").unwrap();
    let (key_id, encoded) = output.split_once(':').unwrap();
    let mut raw = STANDARD.decode(encoded).unwrap();
    let last = raw.last_mut().unwrap();
    *last ^= 1;
    let changed = format!("{key_id}:{}", STANDARD.encode(raw));

    assert_eq!(cipher.decrypt(&changed), Err(CipherError::DecryptionFailed));
}

#[test]
fn fails_when_the_plaintext_is_not_text() {
    let cipher = cipher("k1", KEY_A);
    let built = payload("k1", KEY_A, [3; 12], &[0xff, 0xfe]);

    assert_eq!(cipher.decrypt(&built), Err(CipherError::DecryptionFailed));
}

#[rstest]
#[case::no_separator("k1")]
#[case::bad_base64("k1:!!!")]
#[case::empty_body("k1:")]
#[case::shorter_than_iv_and_tag("k1:AAAA")]
#[case::without_ciphertext(&format!("k1:{}", STANDARD.encode([0_u8; 28])))]
#[case::iv_only(&format!("k1:{}", STANDARD.encode([0_u8; 12])))]
fn refuses_a_malformed_payload(#[case] value: &str) {
    assert_eq!(
        cipher("k1", KEY_A).decrypt(value),
        Err(CipherError::MalformedPayload)
    );
}

#[rstest]
#[case::empty_id("", &STANDARD.encode(KEY_A))]
#[case::id_with_colon("k:1", &STANDARD.encode(KEY_A))]
#[case::id_with_space("k 1", &STANDARD.encode(KEY_A))]
#[case::id_too_long(&"k".repeat(33), &STANDARD.encode(KEY_A))]
#[case::key_not_base64("k1", "not base64!")]
#[case::key_too_short("k1", &STANDARD.encode([1_u8; 31]))]
#[case::key_too_long("k1", &STANDARD.encode([1_u8; 33]))]
#[case::key_empty("k1", "")]
fn refuses_an_unusable_key_or_id(#[case] key_id: &str, #[case] key: &str) {
    assert_eq!(
        AesGcmSecretCipher::new(key_id, key).unwrap_err(),
        CipherError::InvalidKey
    );
}

#[rstest]
#[case("k1")]
#[case("Key_2-b.3")]
#[case(&"k".repeat(32))]
fn accepts_a_key_id_of_letters_digits_and_separators(#[case] key_id: &str) {
    assert!(AesGcmSecretCipher::new(key_id, &STANDARD.encode(KEY_A)).is_ok());
}

#[test]
fn the_debug_output_names_the_key_id_and_never_the_key() {
    let shown = format!("{:?}", cipher("k1", KEY_A));

    assert!(shown.contains("k1"));
    assert!(!shown.contains(&STANDARD.encode(KEY_A)));
}
