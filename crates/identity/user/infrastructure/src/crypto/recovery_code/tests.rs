use user_domain::credential::{RecoveryCodeHasher as _, TokenHash as _};

use super::Argon2RecoveryCodeHasher;
use crate::crypto::Sha256TokenHash;

/// `password_hash("abcd-1234", PASSWORD_ARGON2ID, [...])` of PHP 8.3 with the recovery-code
/// parameters: 19,456 KiB, four passes, one thread.
const PHP_HASH: &str = "$argon2id$v=19$m=19456,t=4,p=1$c2ZKY293dVA1ZnJTUjNjbg$bEi3/MHGiXtWTR7agLbjUnPsOswccAFoI0c9Lb2qoJw";

#[tokio::test]
async fn hashes_with_the_php_parameters_and_matches_regardless_of_case() {
    let hasher = Argon2RecoveryCodeHasher::new();

    let hash = hasher.hash("ABcd-1234").await.unwrap();

    assert!(hash.starts_with("$argon2id$v=19$m=19456,t=4,p=1$"));
    assert!(hasher.matches("abcd-1234", &hash).await.unwrap());
    assert!(hasher.matches("ABCD-1234", &hash).await.unwrap());
    assert!(hasher.matches("AbCd-1234", &hash).await.unwrap());
    assert!(!hasher.matches("abcd-1235", &hash).await.unwrap());
}

#[tokio::test]
async fn matches_a_hash_of_the_php_service() {
    let hasher = Argon2RecoveryCodeHasher::default();

    assert!(hasher.matches("abcd-1234", PHP_HASH).await.unwrap());
    assert!(hasher.matches("ABCD-1234", PHP_HASH).await.unwrap());
    assert!(!hasher.matches("abcd-1235", PHP_HASH).await.unwrap());
}

#[tokio::test]
async fn a_bare_sha256_value_never_matches() {
    let hasher = Argon2RecoveryCodeHasher::with_params(8, 1, 1);
    let sha256 = Sha256TokenHash::new().digest("abcd-1234");

    assert!(!hasher.matches("abcd-1234", &sha256).await.unwrap());
    assert!(!hasher.matches(&sha256, &sha256).await.unwrap());
}

#[tokio::test]
async fn a_text_that_is_not_a_hash_never_matches() {
    let hasher = Argon2RecoveryCodeHasher::with_params(8, 1, 1);

    assert!(!hasher.matches("abcd-1234", "").await.unwrap());
    assert!(
        !hasher
            .matches("abcd-1234", "$argon2id$broken")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn reports_parameters_that_argon2_refuses() {
    let error = Argon2RecoveryCodeHasher::with_params(0, 0, 0)
        .hash("abcd-1234")
        .await
        .unwrap_err();

    assert_ne!(error.reason, "");
}
