use rstest::rstest;
use tokio::time::Instant;
use user_domain::credential::PasswordHasher as _;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use super::{
    Argon2PasswordHasher, ITERATIONS, Limiter, MEMORY_KIB, MIN_HASH_QUEUE, PARALLELISM, TEST_LIMIT,
    failed, hash_share, limiter, run_blocking, run_bounded, run_shared,
};

/// A hash that PHP's `password_hash` produced, from the PHP manual (cost 7).
const PHP_COST_7: &str = "$2y$07$BCryptRequires22Chrcte/VlQH0piJtjXl.0t1XkA8pw9dMXTpOq";

/// `password_hash("Passw0rd!", PASSWORD_BCRYPT, ["cost" => 12])` of PHP 8.3.
const PHP_COST_12: &str = "$2y$12$LN8b3VEKIF24xlCatKWXTurPjxrbA7hMS05NG3j2fixpWqodoc8JW";

/// `password_hash(str_repeat("é", 50), PASSWORD_BCRYPT, ["cost" => 4])` of PHP 8.3: 100 bytes, of
/// which bcrypt reads 72.
const PHP_LONG_MULTIBYTE: &str = "$2y$04$1lgi6E4uuHjkD8oofF6emerne2BZGYO5nT/ohGG4E1UqC9Yk23Flm";

/// A hash that PHP's `password_hash` produced, from the PHP manual (cost 10).
const PHP_COST_10: &str = "$2y$10$.vGA1O9wmRjrwAVXD98HNOgsNpDczlqm3Jq7KnEd1rVAGv3Fykk1a";

/// A hasher with parameters small enough for a test.
fn fast() -> Argon2PasswordHasher {
    Argon2PasswordHasher::with_params(8, 1, 1)
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn hashes_with_argon2id_and_verifies_the_hash() {
    let hasher = fast();

    let hash = hasher.hash("Passw0rd!").await.unwrap();

    assert!(hash.starts_with("$argon2id$v=19$m=8,t=1,p=1$"));
    assert!(hasher.verify(&hash, "Passw0rd!").await.unwrap());
    assert!(!hasher.verify(&hash, "passw0rd!").await.unwrap());
    assert!(!hasher.needs_rehash(&hash));
}

#[test]
fn the_default_parameters_are_the_owasp_setting() {
    assert_eq!((MEMORY_KIB, ITERATIONS, PARALLELISM), (19_456, 2, 1));
    let hash = Argon2PasswordHasher::default().hash_now("secret").unwrap();

    assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn two_hashes_of_one_password_differ() {
    let first = fast().hash("Passw0rd!").await.unwrap();
    let second = fast().hash("Passw0rd!").await.unwrap();

    assert_ne!(first, second);
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_password_with_a_nul_character_is_hashed_and_verified() {
    let hasher = fast();
    let hash = hasher.hash("pass\0word").await.unwrap();

    assert!(hasher.verify(&hash, "pass\0word").await.unwrap());
    assert!(!hasher.verify(&hash, "pass").await.unwrap());
}

#[rstest]
#[case::cost_seven(PHP_COST_7, "rasmuslerdorf")]
#[case::cost_ten(PHP_COST_10, "rasmuslerdorf")]
#[case::cost_twelve(PHP_COST_12, "Passw0rd!")]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn verifies_a_bcrypt_hash_of_the_php_service_and_asks_for_a_rehash(
    #[case] hash: &str,
    #[case] password: &str,
) {
    let hasher = fast();

    assert!(hasher.verify(hash, password).await.unwrap());
    assert!(!hasher.verify(hash, "rasmuslerdorg").await.unwrap());
    assert!(hasher.needs_rehash(hash));
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn reads_a_password_up_to_72_bytes_like_php() {
    let password = "é".repeat(50);

    assert!(fast().verify(PHP_LONG_MULTIBYTE, &password).await.unwrap());
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_bcrypt_hash_never_verifies_a_password_with_a_nul_character() {
    assert!(!fast().verify(PHP_COST_7, "rasmus\0lerdorf").await.unwrap());
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn verifies_an_argon2id_hash_of_other_parameters_and_asks_for_a_rehash() {
    let other = Argon2PasswordHasher::with_params(16, 2, 1);
    let hash = other.hash("Passw0rd!").await.unwrap();

    assert!(fast().verify(&hash, "Passw0rd!").await.unwrap());
    assert!(fast().needs_rehash(&hash));
    assert!(!other.needs_rehash(&hash));
}

#[rstest]
#[case::not_a_hash("plain text")]
#[case::empty("")]
#[case::truncated_bcrypt("$2y$12$abc")]
#[case::non_ascii("$2y$12$ÄÖÜ")]
#[case::sha256("5e884898da28047151d0e56f8dc6292773603d0d6aabbdd62a11ef721d1542d8")]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_text_that_is_not_a_hash_never_verifies_and_needs_a_rehash(#[case] hash: &str) {
    assert_eq!(fast().verify(hash, "anything").await, Ok(false));
    assert!(fast().needs_rehash(hash));
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn an_argon2_hash_without_a_digest_never_verifies() {
    let truncated = "$argon2id$v=19$m=8,t=1,p=1$c29tZXNhbHQ";

    assert_eq!(fast().verify(truncated, "anything").await, Ok(false));
}

#[rstest]
#[case::argon2i("$argon2i$v=19$m=8,t=1,p=1$c29tZXNhbHQ$aGFzaGhhc2hoYXNoaGFzaA")]
#[case::argon2d("$argon2d$v=19$m=8,t=1,p=1$c29tZXNhbHQ$aGFzaGhhc2hoYXNoaGFzaA")]
#[case::no_parameters("$argon2id$v=19$c29tZXNhbHQ$aGFzaGhhc2hoYXNoaGFzaA")]
#[case::other_memory("$argon2id$v=19$m=16,t=1,p=1$c29tZXNhbHQ$aGFzaGhhc2hoYXNoaGFzaA")]
#[case::other_passes("$argon2id$v=19$m=8,t=2,p=1$c29tZXNhbHQ$aGFzaGhhc2hoYXNoaGFzaA")]
#[case::other_lanes("$argon2id$v=19$m=8,t=1,p=2$c29tZXNhbHQ$aGFzaGhhc2hoYXNoaGFzaA")]
fn an_argon2_hash_of_another_kind_or_parameters_needs_a_rehash(#[case] hash: &str) {
    assert!(fast().needs_rehash(hash));
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn reports_parameters_that_argon2_refuses() {
    let error = Argon2PasswordHasher::with_params(1, 1, 1)
        .hash("Passw0rd!")
        .await
        .unwrap_err();

    assert_ne!(error.reason, "");
}

#[rstest]
#[timeout(TEST_LIMIT)]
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
fn the_permits_are_one_per_cpu() {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);

    // Hashes that run in parallel tests hold permits, so only the capacity can be compared.
    assert!((1..=cpus).contains(&limiter().permits.available_permits()));
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_burst_of_hashing_runs_at_most_as_many_tasks_as_there_are_permits() {
    let limit = Arc::new(Limiter::new(2));
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));

    let tasks: Vec<_> = (0..12)
        .map(|_| {
            let (limit, running, peak) =
                (Arc::clone(&limit), Arc::clone(&running), Arc::clone(&peak));
            tokio::spawn(async move {
                run_bounded(&limit, 100, move || {
                    let now = running.fetch_add(1, Ordering::SeqCst).saturating_add(1);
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
    assert_eq!(limit.permits.available_permits(), 2);
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_closed_limit_reports_a_failure_instead_of_waiting() {
    let limit = Limiter::new(1);
    limit.permits.close();

    let error = run_bounded(&limit, 1, || ()).await.unwrap_err();

    assert_ne!(error.reason, "");
    assert!(!error.is_busy());
}

/// Counts itself in and holds its thread until `open`, or for [`TEST_LIMIT`]: a test that failed
/// before it opened could not end otherwise, because its runtime waits for the thread.
fn hold_until(open: &AtomicBool, started: &AtomicUsize) {
    started.fetch_add(1, Ordering::SeqCst);
    let since = Instant::now();
    while !open.load(Ordering::SeqCst) && since.elapsed() < TEST_LIMIT {
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn the_request_after_the_permits_and_the_queue_fails_at_once() {
    const PERMITS: usize = 2;
    const QUEUE: usize = 3;
    let limit = Arc::new(Limiter::new(PERMITS));
    let open = Arc::new(AtomicBool::new(false));
    let started = Arc::new(AtomicUsize::new(0));

    let tasks: Vec<_> = (0..PERMITS + QUEUE)
        .map(|_| {
            let (limit, open, started) =
                (Arc::clone(&limit), Arc::clone(&open), Arc::clone(&started));
            tokio::spawn(async move {
                run_bounded(&limit, QUEUE, move || hold_until(&open, &started)).await
            })
        })
        .collect();
    while started.load(Ordering::SeqCst) < PERMITS || limit.waiting.load(Ordering::SeqCst) < QUEUE {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let refused = run_bounded(&limit, QUEUE, || ()).await.unwrap_err();

    assert!(refused.is_busy());
    assert_eq!(limit.waiting.load(Ordering::SeqCst), QUEUE);
    open.store(true, Ordering::SeqCst);
    for task in tasks {
        task.await.unwrap().unwrap();
    }
    assert_eq!(limit.waiting.load(Ordering::SeqCst), 0);
    assert!(run_bounded(&limit, QUEUE, || ()).await.is_ok());
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn an_abandoned_wait_gives_its_place_back() {
    let limit = Arc::new(Limiter::new(1));
    let held = limit.permits.acquire().await.unwrap();
    let waiter = {
        let limit = Arc::clone(&limit);
        tokio::spawn(async move { run_bounded(&limit, 1, || ()).await })
    };
    while limit.waiting.load(Ordering::SeqCst) < 1 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }

    waiter.abort();
    assert!(waiter.await.unwrap_err().is_cancelled());
    drop(held);

    assert_eq!(limit.waiting.load(Ordering::SeqCst), 0);
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_hasher_without_waiting_room_refuses_a_check_when_every_cpu_is_busy() {
    let hasher = fast().with_max_waiters(0);
    let stored = hasher.hash_now("Passw0rd!").unwrap();
    let held = limiter()
        .permits
        .acquire_many(u32::try_from(limiter().permits.available_permits()).unwrap())
        .await
        .unwrap();

    let error = hasher.verify(&stored, "Passw0rd!").await.unwrap_err();
    drop(held);

    assert!(error.is_busy());
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_new_hash_waits_for_a_cpu_while_the_queue_has_room() {
    let hasher = fast();
    // Every permit, waited for: parallel tests may hold some of them for a moment.
    let held = limiter()
        .permits
        .acquire_many(u32::try_from(limiter_capacity()).unwrap())
        .await
        .unwrap();

    let pending = tokio::spawn(async move { hasher.hash("Passw0rd!").await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!pending.is_finished());
    drop(held);

    assert!(pending.await.unwrap().is_ok());
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_new_hash_is_refused_at_once_when_the_share_and_its_queue_are_full() {
    let share = Limiter::new(1);
    let held = share.permits.acquire().await.unwrap();

    let error = run_shared(&share, 0, || ()).await.unwrap_err();
    drop(held);

    assert!(error.is_busy());
    assert!(run_shared(&share, 0, || ()).await.is_ok());
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_hasher_with_no_waiting_room_still_queues_a_batch_of_hashes() {
    let hasher = fast().with_max_waiters(0);

    let tasks: Vec<_> = (0..8)
        .map(|_| tokio::spawn(async move { hasher.hash("Passw0rd!").await }))
        .collect();

    assert_eq!(tasks.len(), 8);
    for task in tasks {
        task.await.unwrap().unwrap();
    }
    const { assert!(MIN_HASH_QUEUE >= 100 + 100) };
}

#[test]
fn the_hashes_get_half_the_cpus_and_at_least_one() {
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);

    assert_eq!(hash_share(), (cpus / 2).max(1));
    assert!(hash_share() <= limiter_capacity());
}

fn limiter_capacity() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_burst_of_new_hashes_never_runs_more_than_their_share() {
    let share = Arc::new(Limiter::new(2));
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));

    let tasks: Vec<_> = (0..10)
        .map(|_| {
            let (share, running, peak) =
                (Arc::clone(&share), Arc::clone(&running), Arc::clone(&peak));
            tokio::spawn(async move {
                run_shared(&share, 100, move || {
                    let now = running.fetch_add(1, Ordering::SeqCst).saturating_add(1);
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

    assert!(peak.load(Ordering::SeqCst) <= 2);
    assert_eq!(share.permits.available_permits(), 2);
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_closed_share_reports_a_failure_instead_of_waiting() {
    let share = Limiter::new(1);
    share.permits.close();

    let error = run_shared(&share, 1, || ()).await.unwrap_err();

    assert!(!error.is_busy());
}

#[test]
fn a_hasher_queues_sixty_four_hashes_per_cpu_unless_it_was_given_a_bound() {
    assert_eq!(fast().queue(), 64 * limiter_capacity());
    assert_eq!(fast().with_max_waiters(0).queue(), 0);
    assert_eq!(fast().with_max_waiters(7).queue(), 7);
}

/// Time of one hash per algorithm and setting, on this machine:
/// `cargo test -p user-infrastructure --release --lib -- --ignored --nocapture --test-threads=1 password_timing`.
#[tokio::test]
#[ignore = "a timing measurement, not a check"]
async fn password_timing() {
    for cost in [15_u32, 12, 10] {
        let started = Instant::now();
        bcrypt::hash("Passw0rd!", cost).unwrap();
        eprintln!("bcrypt cost {cost}: {:?}", started.elapsed());
    }
    let hasher = Argon2PasswordHasher::default();
    let hash = hasher.hash_now("Passw0rd!").unwrap();
    let started = Instant::now();
    for _ in 0..10 {
        hasher.hash_now("Passw0rd!").unwrap();
    }
    eprintln!(
        "argon2id m=19456 t=2 p=1, hash: {:?}",
        started.elapsed() / 10
    );
    let started = Instant::now();
    for _ in 0..10 {
        assert!(hasher.verify(&hash, "Passw0rd!").await.unwrap());
    }
    eprintln!(
        "argon2id m=19456 t=2 p=1, verify: {:?}",
        started.elapsed() / 10
    );
}
