use rstest::rstest;
use user_domain::credential::{RecoveryCodeHasher as _, TokenHash as _};

use super::Argon2RecoveryCodeHasher;
use crate::crypto::Sha256TokenHash;
use crate::crypto::password::{TEST_LIMIT, limiter_for_tests};

/// `password_hash("abcd-1234", PASSWORD_ARGON2ID, [...])` of PHP 8.3 with the recovery-code
/// parameters of the PHP service: 19,456 KiB, four passes, one thread.
const PHP_HASH: &str = "$argon2id$v=19$m=19456,t=4,p=1$c2ZKY293dVA1ZnJTUjNjbg$bEi3/MHGiXtWTR7agLbjUnPsOswccAFoI0c9Lb2qoJw";

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn hashes_with_the_php_parameters_and_matches_regardless_of_case() {
    let hasher = Argon2RecoveryCodeHasher::new();

    let hash = hasher.hash("ABcd-1234").await.unwrap();

    assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
    assert!(hasher.matches("abcd-1234", &hash).await.unwrap());
    assert!(hasher.matches("ABCD-1234", &hash).await.unwrap());
    assert!(hasher.matches("AbCd-1234", &hash).await.unwrap());
    assert!(!hasher.matches("abcd-1235", &hash).await.unwrap());
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn matches_a_hash_of_the_php_service() {
    let hasher = Argon2RecoveryCodeHasher::default();

    assert!(hasher.matches("abcd-1234", PHP_HASH).await.unwrap());
    assert!(hasher.matches("ABCD-1234", PHP_HASH).await.unwrap());
    assert!(!hasher.matches("abcd-1235", PHP_HASH).await.unwrap());
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_bare_sha256_value_never_matches() {
    let hasher = Argon2RecoveryCodeHasher::with_params(8, 1, 1);
    let sha256 = Sha256TokenHash::new().digest("abcd-1234");

    assert!(!hasher.matches("abcd-1234", &sha256).await.unwrap());
    assert!(!hasher.matches(&sha256, &sha256).await.unwrap());
}

#[rstest]
#[timeout(TEST_LIMIT)]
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

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn reports_parameters_that_argon2_refuses() {
    let error = Argon2RecoveryCodeHasher::with_params(0, 0, 0)
        .hash("abcd-1234")
        .await
        .unwrap_err();

    assert_ne!(error.reason, "");
}

fn resident_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("VmRSS:").map(str::to_owned))
        })
        .and_then(|rest| rest.split_whitespace().next().and_then(|n| n.parse().ok()))
        .unwrap_or_default()
}

/// Timing and memory of the recovery-code paths at the production parameters:
/// `cargo test -p user-infrastructure --release --lib -- --ignored --nocapture recovery_code_timing`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a timing measurement, not a check"]
async fn recovery_code_timing() {
    use tokio::time::Instant;
    let hasher = Argon2RecoveryCodeHasher::new();
    let started = Instant::now();
    let mut batch = tokio::task::JoinSet::new();
    for index in 0..8 {
        batch.spawn(async move { hasher.hash(&format!("abcd-123{index}")).await.unwrap() });
    }
    let stored = batch.join_all().await;
    eprintln!("issue 8 codes (parallel): {:?}", started.elapsed());
    let started = Instant::now();
    for index in 0..8 {
        hasher.hash(&format!("abcd-123{index}")).await.unwrap();
    }
    eprintln!("issue 8 codes (one by one): {:?}", started.elapsed());
    let started = Instant::now();
    let mut checks = tokio::task::JoinSet::new();
    for hash in stored {
        checks.spawn(async move { hasher.matches("zzzz-9999", &hash).await.unwrap() });
    }
    checks.join_all().await;
    eprintln!(
        "verify against 8 stored (parallel): {:?}",
        started.elapsed()
    );
    let before = resident_kib();
    for _ in 0..25 {
        let mut batch = tokio::task::JoinSet::new();
        for index in 0..8 {
            batch.spawn(async move { hasher.hash(&format!("abcd-123{index}")).await.unwrap() });
        }
        batch.join_all().await;
    }
    eprintln!(
        "RSS before {before} KiB, after 25 batches {} KiB",
        resident_kib()
    );
}

#[rstest]
#[timeout(TEST_LIMIT)]
#[tokio::test]
async fn a_recovery_code_check_is_refused_at_once_when_every_cpu_is_busy_and_the_queue_is_full() {
    let hasher = Argon2RecoveryCodeHasher::with_params(8, 1, 1).with_max_waiters(0);
    let stored = hasher.hash("abcd-1234").await.unwrap();
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let held = limiter_for_tests()
        .acquire_many(u32::try_from(cpus).unwrap())
        .await
        .unwrap();

    let error = hasher.matches("abcd-1234", &stored).await.unwrap_err();
    drop(held);

    assert!(error.is_busy());
    assert!(hasher.matches("abcd-1234", &stored).await.unwrap());
}
