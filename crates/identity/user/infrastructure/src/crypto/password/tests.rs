use rstest::rstest;
use user_domain::credential::PasswordHasher as _;

use super::{BCRYPT_COST, BcryptPasswordHasher, failed, run_blocking};

/// A hash that PHP's `password_hash` produced, from the PHP manual (cost 7).
const PHP_COST_7: &str = "$2y$07$BCryptRequires22Chrcte/VlQH0piJtjXl.0t1XkA8pw9dMXTpOq";

/// `password_hash("Passw0rd!", PASSWORD_BCRYPT, ["cost" => 12])` of PHP 8.3.
const PHP_COST_12: &str = "$2y$12$LN8b3VEKIF24xlCatKWXTurPjxrbA7hMS05NG3j2fixpWqodoc8JW";

/// `password_hash(str_repeat("é", 50), PASSWORD_BCRYPT, ["cost" => 4])` of PHP 8.3: 100 bytes, of
/// which bcrypt reads 72.
const PHP_LONG_MULTIBYTE: &str = "$2y$04$1lgi6E4uuHjkD8oofF6emerne2BZGYO5nT/ohGG4E1UqC9Yk23Flm";

/// A hash that PHP's `password_hash` produced, from the PHP manual (cost 10).
const PHP_COST_10: &str = "$2y$10$.vGA1O9wmRjrwAVXD98HNOgsNpDczlqm3Jq7KnEd1rVAGv3Fykk1a";

#[tokio::test]
async fn hashes_with_cost_twelve_and_verifies_php_and_new_hashes() {
    let hasher = BcryptPasswordHasher::new();

    let hash = hasher.hash("Passw0rd!").await.unwrap();

    assert!(hash.starts_with("$2b$12$"));
    assert_eq!(hash.len(), 60);
    assert!(hasher.verify(&hash, "Passw0rd!").await.unwrap());
    assert!(!hasher.verify(&hash, "passw0rd!").await.unwrap());
    let php_form = hash.replacen("$2b$", "$2y$", 1);
    assert!(hasher.verify(&php_form, "Passw0rd!").await.unwrap());
    assert!(!hasher.needs_rehash(&hash));
    assert!(!hasher.needs_rehash(&php_form));
}

#[tokio::test]
async fn verifies_a_php_hash_of_cost_twelve_and_does_not_ask_for_a_rehash() {
    let hasher = BcryptPasswordHasher::new();

    assert!(hasher.verify(PHP_COST_12, "Passw0rd!").await.unwrap());
    assert!(!hasher.needs_rehash(PHP_COST_12));
}

#[tokio::test]
async fn reads_a_password_up_to_72_bytes_like_php() {
    let hasher = BcryptPasswordHasher::new();
    let password = "é".repeat(50);

    assert!(hasher.verify(PHP_LONG_MULTIBYTE, &password).await.unwrap());
}

#[tokio::test]
async fn two_hashes_of_one_password_differ() {
    let hasher = BcryptPasswordHasher::with_cost(4);

    let first = hasher.hash("Passw0rd!").await.unwrap();
    let second = hasher.hash("Passw0rd!").await.unwrap();

    assert_ne!(first, second);
}

#[rstest]
#[case::cost_seven(PHP_COST_7, "rasmuslerdorf")]
#[case::cost_ten(PHP_COST_10, "rasmuslerdorf")]
#[tokio::test]
async fn verifies_a_hash_of_the_php_service(#[case] hash: &str, #[case] password: &str) {
    let hasher = BcryptPasswordHasher::new();

    assert!(hasher.verify(hash, password).await.unwrap());
    assert!(!hasher.verify(hash, "rasmuslerdorg").await.unwrap());
}

#[rstest]
#[case::another_cost(PHP_COST_7)]
#[case::another_cost_ten(PHP_COST_10)]
#[case::not_a_hash("plain text")]
#[case::empty("")]
#[case::argon2("$argon2id$v=19$m=19456,t=4,p=1$c29tZXNhbHQ$aGFzaGhhc2hoYXNoaGFzaA")]
#[case::bad_cost("$2y$ab$BCryptRequires22Chrcte/VlQH0piJtjXl.0t1XkA8pw9dMXTpOq")]
fn asks_for_a_rehash_unless_the_hash_is_bcrypt_at_cost_twelve(#[case] hash: &str) {
    assert!(BcryptPasswordHasher::new().needs_rehash(hash));
}

#[rstest]
#[case::empty("")]
#[case::not_a_hash("plain text")]
#[case::truncated("$2y$12$abc")]
#[case::non_ascii("$2y$12$ÄÖÜ")]
#[tokio::test]
async fn a_text_that_is_not_a_hash_never_verifies(#[case] hash: &str) {
    let result = BcryptPasswordHasher::new().verify(hash, "anything").await;

    assert_eq!(result, Ok(false));
}

#[tokio::test]
async fn refuses_a_password_with_a_nul_character_like_php_and_never_verifies_one() {
    let hasher = BcryptPasswordHasher::with_cost(4);
    let hash = hasher.hash("pass").await.unwrap();

    let error = hasher.hash("pass\0word").await.unwrap_err();

    assert_eq!(
        error.reason,
        "a bcrypt password must not contain a NUL character"
    );
    assert!(!hasher.verify(&hash, "pass\0word").await.unwrap());
}

#[tokio::test]
async fn reports_a_cost_that_bcrypt_refuses() {
    let error = BcryptPasswordHasher::with_cost(3)
        .hash("Passw0rd!")
        .await
        .unwrap_err();

    assert_ne!(error.reason, "");
}

#[tokio::test]
async fn reports_a_hashing_task_that_did_not_finish() {
    let error = run_blocking(|| -> () { panic!("the worker panics") })
        .await
        .unwrap_err();

    assert_ne!(error.reason, "");
}

#[test]
fn a_failure_keeps_the_text_of_its_cause() {
    assert_eq!(failed("because").reason, "because");
}

#[test]
fn the_default_hasher_is_the_production_one() {
    assert!(!BcryptPasswordHasher::default().needs_rehash(PHP_COST_12));
    assert!(BcryptPasswordHasher::with_cost(4).needs_rehash(PHP_COST_12));
}

#[test]
fn the_cost_is_twelve() {
    assert_eq!(BCRYPT_COST, 12);
}
