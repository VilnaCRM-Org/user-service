use super::{CipherError, PayloadCipher};

const AAD: &[u8] = b"event|type|subscriber|role";

#[test]
fn a_sealed_payload_opens_to_the_text_that_was_sealed() {
    let cipher = PayloadCipher::new("secret-one");

    let sealed = cipher.seal(b"token=abc", AAD).unwrap();

    assert_eq!(cipher.open(&sealed, AAD).unwrap(), b"token=abc");
}

#[test]
fn the_sealed_text_starts_with_the_key_id_and_hides_the_plaintext() {
    let cipher = PayloadCipher::new("secret-one");

    let sealed = cipher.seal(b"token=abc", AAD).unwrap();

    assert!(sealed.starts_with(&format!("{}:", cipher.key_id())));
    assert_eq!(cipher.key_id().len(), 8);
    assert!(!sealed.contains("token"));
}

#[test]
fn two_seals_of_one_text_differ() {
    let cipher = PayloadCipher::new("secret-one");

    assert_ne!(
        cipher.seal(b"same", AAD).unwrap(),
        cipher.seal(b"same", AAD).unwrap()
    );
}

#[test]
fn a_payload_sealed_with_another_key_is_refused_by_its_key_id() {
    let sealed = PayloadCipher::new("secret-one").seal(b"x", AAD).unwrap();

    assert_eq!(
        PayloadCipher::new("secret-two").open(&sealed, AAD),
        Err(CipherError::UnknownKey)
    );
}

#[test]
fn a_payload_moved_to_another_delivery_does_not_authenticate() {
    let cipher = PayloadCipher::new("secret-one");
    let sealed = cipher.seal(b"x", AAD).unwrap();

    assert_eq!(cipher.open(&sealed, b"other"), Err(CipherError::Decrypt));
}

#[test]
fn an_altered_payload_does_not_authenticate() {
    let cipher = PayloadCipher::new("secret-one");
    let sealed = cipher.seal(b"x", AAD).unwrap();
    let mut altered = sealed.into_bytes();
    let middle = altered.len() / 2 + 4;
    altered[middle] = if altered[middle] == b'A' { b'B' } else { b'A' };

    assert_eq!(
        cipher.open(&String::from_utf8(altered).unwrap(), AAD),
        Err(CipherError::Decrypt)
    );
}

#[test]
fn a_malformed_payload_is_refused() {
    let cipher = PayloadCipher::new("secret-one");
    let prefix = cipher.key_id().to_owned();

    assert_eq!(
        cipher.open("no separator", AAD),
        Err(CipherError::Malformed)
    );
    assert_eq!(
        cipher.open(&format!("{prefix}:!!!"), AAD),
        Err(CipherError::Malformed)
    );
    assert_eq!(
        cipher.open(&format!("{prefix}:AAAA"), AAD),
        Err(CipherError::Malformed)
    );
}

#[test]
fn the_debug_text_names_the_key_id_and_never_the_key() {
    let text = format!("{:?}", PayloadCipher::new("secret-one"));

    assert!(text.contains("key_id"));
    assert!(!text.contains("secret-one"));
}
