//! S14.10: a key that was generated again stops the service; two processes with the same sealed
//! keys accept the tokens of each other.

use std::time::Duration;

use sqlx::PgPool;

use service::cli::ServeArgs;
use service::config::Config;
use service::key_guard::{KeyChanged, KeyGuard};
use shared_infrastructure::persistence::MIGRATOR;
use test_support::keys::OTHER_PRIVATE_PEM;
use test_support::log::LogRecorder;

use crate::account_write_races::owner;
use crate::in_process::{Call, Stack};
use crate::support::{Scratch, database_url, serve, stack_with};

const QUICK: Duration = Duration::from_millis(20);
const PATIENCE: Duration = Duration::from_secs(10);

fn as_pairs<'a>(owned: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
    owned
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect()
}

fn config(two_factor_key: &str, accepted: &str) -> Config {
    let mut args = ServeArgs {
        app_env: Some("test".to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    args.auth.oauth_encryption_key = Some("oauth-key".to_owned());
    args.auth.two_factor_encryption_key = Some(two_factor_key.to_owned());
    args.auth.accepted_key_changes = Some(accepted.to_owned());
    Config::from_args(args).unwrap()
}

/// Runs the guard until it finds a changed key or `done` completes, for [`PATIENCE`] at most.
async fn outcome(
    pool: &PgPool,
    config: &Config,
    done: impl Future<Output = ()>,
) -> Option<KeyChanged> {
    let guard = KeyGuard::new(pool.clone(), config).with_interval(QUICK);
    tokio::time::timeout(PATIENCE, async {
        tokio::select! {
            changed = guard.changed() => Some(changed),
            () = done => None,
        }
    })
    .await
    .unwrap()
}

/// Completes long after a run that finds no changed key has ended.
fn long_enough() -> impl Future<Output = ()> {
    tokio::time::sleep(Duration::from_secs(1))
}

/// Lets the guard record the keys of `config` in a database that knows none yet.
async fn record(pool: &PgPool, config: &Config) {
    let recorded = async {
        let rows = "SELECT count(*) FROM key_fingerprints WHERE name = 'two-factor-encryption'";
        while sqlx::query_scalar::<_, i64>(rows)
            .fetch_one(pool)
            .await
            .unwrap()
            == 0
        {
            tokio::time::sleep(QUICK).await;
        }
    };
    assert_eq!(outcome(pool, config, recorded).await, None);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_key_that_was_generated_again_is_found(pool: PgPool) {
    record(&pool, &config("first", "")).await;

    let same = outcome(&pool, &config("first", ""), long_enough()).await;
    let other = outcome(&pool, &config("second", ""), std::future::pending()).await;

    assert_eq!(
        (same, other),
        (None, Some(KeyChanged("two-factor-encryption")))
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_planned_rotation_is_accepted_and_the_new_key_is_known_from_then_on(pool: PgPool) {
    record(&pool, &config("first", "")).await;
    let (recorder, _guard) = LogRecorder::install();
    let logged = async {
        while !recorder.lines().iter().any(|line| {
            line.message == "accepted the change of a key"
                && line.field("key") == Some("two-factor-encryption")
        }) {
            tokio::time::sleep(QUICK).await;
        }
    };

    let accepting = config("second", "two-factor-encryption");
    let accepted = outcome(&pool, &accepting, logged).await;
    let afterwards = outcome(&pool, &config("second", ""), long_enough()).await;

    assert_eq!((accepted, afterwards), (None, None));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_guard_waits_for_the_migration_and_says_so_once(pool: PgPool) {
    record(&pool, &config("first", "")).await;
    sqlx::query("ALTER TABLE key_fingerprints RENAME TO key_fingerprints_away")
        .execute(&pool)
        .await
        .unwrap();
    let (recorder, _guard) = LogRecorder::install();
    let settings = config("second", "");
    let guard = KeyGuard::new(pool.clone(), &settings).with_interval(QUICK);
    let mut changed = Box::pin(guard.changed());

    let attempts = || -> Vec<_> {
        recorder
            .lines()
            .into_iter()
            .filter(|line| line.message == "the fingerprints of the keys could not be compared")
            .collect()
    };
    let second_attempt = async {
        while attempts().len() < 2 {
            tokio::time::sleep(QUICK).await;
        }
    };

    let waited = tokio::time::timeout(PATIENCE, async {
        tokio::select! {
            found = &mut changed => Some(found),
            () = second_attempt => None,
        }
    })
    .await;
    sqlx::query("ALTER TABLE key_fingerprints_away RENAME TO key_fingerprints")
        .execute(&pool)
        .await
        .unwrap();
    let found = tokio::time::timeout(PATIENCE, changed).await;

    assert_eq!(waited, Ok(None));
    assert_eq!(found, Ok(KeyChanged("two-factor-encryption")));
    // The missing table is a warning once, and every further attempt is only a debug entry.
    let lines = attempts();
    assert_eq!(lines[0].level, tracing::Level::WARN);
    for line in &lines {
        assert!(line.field("error").unwrap().contains("key_fingerprints"));
    }
    assert!(
        lines[1..]
            .iter()
            .all(|line| line.level == tracing::Level::DEBUG),
        "{lines:?}"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_service_stops_with_a_failure_on_a_changed_key(pool: PgPool) {
    let scratch = Scratch::new();
    let url = database_url(&pool).await;
    let mut variables = stack_with(&url);
    let first = serve(&scratch, &as_pairs(&variables));
    // The first process has recorded its keys once the row is there.
    tokio::time::timeout(PATIENCE, async {
        loop {
            let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM key_fingerprints")
                .fetch_one(&pool)
                .await
                .unwrap();
            if rows == 4 {
                break;
            }
            tokio::time::sleep(QUICK).await;
        }
    })
    .await
    .unwrap();
    let first = first.terminate();

    variables.push((
        "OAUTH_ENCRYPTION_KEY",
        "another-oauth-encryption-key-of-32-bytes".to_owned(),
    ));
    let second = serve(&scratch, &as_pairs(&variables)).finish();

    assert_eq!(first.code, Some(0));
    assert_eq!(second.code, Some(1));
    assert!(
        second
            .lines
            .iter()
            .any(|line| line["message"] == "a key changed, shutting down"
                && line["key"] == "oauth-encryption"),
        "{:?}",
        second.lines
    );
    assert_eq!(second.messages().last(), Some(&"serve failed"));
}

/// The status that `verifier` answers to a protected request with a token that `issuer` gave out.
async fn accepted_by(issuer: &Stack, verifier: &Stack, pool: &PgPool, email: &str) -> u16 {
    let owner = owner(issuer, pool, email).await;
    let call = Call {
        method: "GET",
        path: "/api/users",
        bearer: Some(&owner.token),
        body: None,
    };
    verifier.send(call).await.status
}

/// Two pods mount the same sealed key pair: nothing but the keys and the database is shared.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_instance_accepts_the_token_of_the_first_only_with_the_same_keys(pool: PgPool) {
    let scratch = Scratch::new();
    let url = database_url(&pool).await;
    let first = Stack::new(&url);
    let second = Stack::new(&url);
    let mut stranger = Stack::new(&url);
    scratch.write(
        "stranger.pem",
        std::str::from_utf8(OTHER_PRIVATE_PEM).unwrap(),
    );
    let key = scratch.path().join("stranger.pem");
    stranger.config.auth.jwt_private_key_file = key.to_str().unwrap().to_owned();

    let same_keys = accepted_by(&first, &second, &pool, "one@example.com").await;
    let other_keys = accepted_by(&stranger, &second, &pool, "two@example.com").await;

    assert_eq!((same_keys, other_keys), (200, 401));
}
