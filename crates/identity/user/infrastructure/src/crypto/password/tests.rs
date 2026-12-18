use rstest::rstest;
use user_domain::credential::PasswordHasher as _;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Semaphore;

use super::{BCRYPT_COST, BcryptPasswordHasher, failed, permits, run_blocking, run_bounded};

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
async fn hashes_with_the_configured_cost_and_verifies_php_and_new_hashes() {
    let hasher = BcryptPasswordHasher::with_cost(12);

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
    let hasher = BcryptPasswordHasher::with_cost(12);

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
    let hasher = BcryptPasswordHasher::with_cost(12);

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
fn asks_for_a_rehash_unless_the_hash_is_bcrypt_at_the_configured_cost(#[case] hash: &str) {
    assert!(BcryptPasswordHasher::with_cost(12).needs_rehash(hash));
}

#[test]
fn a_hash_of_cost_twelve_is_upgraded_when_the_environment_asks_for_fifteen() {
    let hasher = BcryptPasswordHasher::with_cost(15);

    assert!(hasher.needs_rehash(PHP_COST_12));
    assert!(!BcryptPasswordHasher::with_cost(12).needs_rehash(PHP_COST_12));
}

#[test]
fn a_hash_of_a_higher_cost_is_downgraded_to_the_configured_one() {
    let hasher = BcryptPasswordHasher::with_cost(4);

    assert!(hasher.needs_rehash(PHP_COST_12));
    assert!(!hasher.needs_rehash("$2y$04$1lgi6E4uuHjkD8oofF6emerne2BZGYO5nT/ohGG4E1UqC9Yk23Flm"));
}

#[rstest]
#[case::empty("")]
#[case::not_a_hash("plain text")]
#[case::truncated("$2y$12$abc")]
#[case::non_ascii("$2y$12$ÄÖÜ")]
#[tokio::test]
async fn a_text_that_is_not_a_hash_never_verifies(#[case] hash: &str) {
    let result = BcryptPasswordHasher::with_cost(12)
        .verify(hash, "anything")
        .await;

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
fn the_default_hasher_has_the_cost_of_php_production() {
    assert_eq!(BCRYPT_COST, 15);
    assert!(BcryptPasswordHasher::default().needs_rehash(PHP_COST_12));
    assert!(
        !BcryptPasswordHasher::new()
            .needs_rehash("$2y$15$BCryptRequires22Chrcte/VlQH0piJtjXl.0t1XkA8pw9dMXTpOq")
    );
}

#[test]
fn the_permits_are_one_per_cpu() {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);

    assert_eq!(permits().available_permits(), cpus);
}

#[tokio::test]
async fn a_burst_of_hashing_runs_at_most_as_many_tasks_as_there_are_permits() {
    let limit = Arc::new(Semaphore::new(2));
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));

    let tasks: Vec<_> = (0..12)
        .map(|_| {
            let (limit, running, peak) =
                (Arc::clone(&limit), Arc::clone(&running), Arc::clone(&peak));
            tokio::spawn(async move {
                run_bounded(&limit, move || {
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(20));
                    running.fetch_sub(1, Ordering::SeqCst);
                })
                .await
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap().unwrap();
    }

    assert_eq!(peak.load(Ordering::SeqCst), 2);
    assert_eq!(limit.available_permits(), 2);
}

#[tokio::test]
async fn a_closed_limit_reports_a_failure_instead_of_waiting() {
    let limit = Semaphore::new(1);
    limit.close();

    let error = run_bounded(&limit, || ()).await.unwrap_err();

    assert_ne!(error.reason, "");
}

#[tokio::test]
async fn a_hash_is_replaced_at_the_new_cost_after_the_environment_raises_it() {
    let old = BcryptPasswordHasher::with_cost(4);
    let new = BcryptPasswordHasher::with_cost(5);
    let hash = old.hash("Passw0rd!").await.unwrap();

    assert!(new.verify(&hash, "Passw0rd!").await.unwrap());
    assert!(new.needs_rehash(&hash));
    let upgraded = new.hash("Passw0rd!").await.unwrap();

    assert!(upgraded.starts_with("$2b$05$"));
    assert!(!new.needs_rehash(&upgraded));
    assert!(new.verify(&upgraded, "Passw0rd!").await.unwrap());
}

#[tokio::test]
async fn a_hash_made_now_verifies_at_the_cost_of_the_hasher() {
    let hasher = BcryptPasswordHasher::with_cost(4);

    let hash = hasher.hash_now("secret").unwrap();

    assert!(!hasher.needs_rehash(&hash));
    assert!(hasher.verify(&hash, "secret").await.unwrap());
    assert!(
        BcryptPasswordHasher::with_cost(40)
            .hash_now("secret")
            .is_err()
    );
}
