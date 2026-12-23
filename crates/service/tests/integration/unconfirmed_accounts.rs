//! The reaper removes the accounts that stayed unconfirmed past `UNCONFIRMED_ACCOUNT_TTL` through
//! the removal of an account, so that every cleanup runs, and leaves the others alone.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use oauth_domain::client::{Client, ClientId};
use oauth_domain::repository::{AccessTokenRepository as _, ClientRepository as _};
use oauth_domain::scope::Scope;
use oauth_domain::token::{AccessToken, TokenId};
use oauth_infrastructure::persistence::access_token::PgAccessTokenRepository;
use oauth_infrastructure::persistence::client::PgClientRepository;
use service::bootstrap::deletion_cleanups;
use shared_domain::Clock;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::record;
use user_application::command::reap_unconfirmed_accounts::{
    UnconfirmedAccountReaper, UnconfirmedAccountReaperPorts,
};
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::persistence::{PgAccountRemover, PgUserRepository};

const TTL: Duration = Duration::from_hours(24 * 30);
/// Well past the TTL, and a second past it.
const MUCH_OLDER: Duration = Duration::from_hours(24 * 60);
const JUST_OLDER: Duration = Duration::from_secs(24 * 30 * 3_600 + 1);

const OLD_UNCONFIRMED: &str = "00000000-0000-4000-8000-000000000001";
const OLD_WITH_PASSKEY: &str = "00000000-0000-4000-8000-000000000002";
const YOUNG_UNCONFIRMED: &str = "00000000-0000-4000-8000-000000000003";
const OLD_CONFIRMED: &str = "00000000-0000-4000-8000-000000000004";

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(498_514))
        .unwrap()
}

fn reaper(pool: &PgPool) -> UnconfirmedAccountReaper {
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(now()));
    UnconfirmedAccountReaper::new(UnconfirmedAccountReaperPorts {
        accounts: Arc::new(PgUserRepository::new(pool.clone())),
        remover: Arc::new(PgAccountRemover::uncached(pool.clone())),
        cleanups: deletion_cleanups(),
        clock,
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        events_topic: "user.events.v1".to_owned(),
    })
}

/// A user whose row was created `age` before the instant of the test.
async fn user(pool: &PgPool, id: &str, confirmed: bool, age: Duration) {
    let mut row = record(id, &format!("{id}@example.com"));
    row.confirmed = confirmed;
    PgUserRepository::new(pool.clone())
        .save(&User::restore(row))
        .await
        .unwrap();
    sqlx::query("UPDATE users SET created_at = $2 WHERE id = $1")
        .bind(uuid::Uuid::parse_str(id).unwrap())
        .bind(time::OffsetDateTime::from(now().checked_sub(age).unwrap()))
        .execute(pool)
        .await
        .unwrap();
}

/// A session, a passkey and a provider account of `id`.
async fn credentials(pool: &PgPool, id: &str) {
    sqlx::query(
        "INSERT INTO auth_sessions (id, user_id, ip_address, user_agent, created_at, expires_at) \
         VALUES ($1, $2, '127.0.0.1', 'agent', now(), now() + interval '1 day')",
    )
    .bind(format!("session-{id}"))
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO passkey_credentials (id, user_id, credential_id, public_key, user_handle, \
         label, created_at) VALUES ($1, $2, $1, 'key', 'handle', 'laptop', now())",
    )
    .bind(format!("passkey-{id}"))
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO social_identities (id, provider, provider_id, user_id, created_at, \
         last_used_at) VALUES ($1, 'github', $1, $2, now(), now())",
    )
    .bind(format!("social-{id}"))
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

async fn count(pool: &PgPool, table: Table, user_id: &str) -> i64 {
    let sql = match table {
        Table::Passkeys => "SELECT count(*) FROM passkey_credentials WHERE user_id = $1",
        Table::Social => "SELECT count(*) FROM social_identities WHERE user_id = $1",
    };
    sqlx::query_scalar(sql)
        .bind(user_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[derive(Clone, Copy)]
enum Table {
    Passkeys,
    Social,
}

async fn exists(pool: &PgPool, id: &str) -> bool {
    PgUserRepository::new(pool.clone())
        .find_by_id(id)
        .await
        .unwrap()
        .is_some()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_unconfirmed_account_past_the_ttl_goes_with_everything_it_owns(pool: PgPool) {
    user(&pool, OLD_UNCONFIRMED, false, MUCH_OLDER).await;
    user(&pool, OLD_WITH_PASSKEY, false, JUST_OLDER).await;
    user(&pool, YOUNG_UNCONFIRMED, false, Duration::from_hours(24)).await;
    user(&pool, OLD_CONFIRMED, true, MUCH_OLDER).await;
    for id in [
        OLD_UNCONFIRMED,
        OLD_WITH_PASSKEY,
        YOUNG_UNCONFIRMED,
        OLD_CONFIRMED,
    ] {
        credentials(&pool, id).await;
    }
    PgClientRepository::new(pool.clone())
        .save(&Client::new(
            ClientId::parse("alpha").unwrap(),
            "Alpha".to_owned(),
            None,
        ))
        .await
        .unwrap();
    let clock: Arc<dyn Clock> = Arc::new(FakeClock::at(now()));
    let token = AccessToken::new(
        TokenId::parse("access-old").unwrap(),
        now().checked_add(Duration::from_hours(1)).unwrap(),
        ClientId::parse("alpha").unwrap(),
        Some(format!("{OLD_UNCONFIRMED}@example.com")),
        vec![Scope::Email],
    );
    PgAccessTokenRepository::new(pool.clone(), clock)
        .save(&token)
        .await
        .unwrap();

    for id in [OLD_UNCONFIRMED, OLD_CONFIRMED] {
        sqlx::query(
            "INSERT INTO oauth2_family_generations (user_identifier, client, generation) \
             VALUES ($1, 'alpha', 2)",
        )
        .bind(format!("{id}@example.com"))
        .execute(&pool)
        .await
        .unwrap();
    }

    let removed = reaper(&pool).reap(now(), TTL).await.unwrap();

    assert_eq!(removed, 2);
    let families: Vec<String> =
        sqlx::query_scalar("SELECT user_identifier FROM oauth2_family_generations")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(families, [format!("{OLD_CONFIRMED}@example.com")]);
    for id in [OLD_UNCONFIRMED, OLD_WITH_PASSKEY] {
        assert!(!exists(&pool, id).await, "{id} is removed");
        assert_eq!(count(&pool, Table::Passkeys, id).await, 0);
        assert_eq!(count(&pool, Table::Social, id).await, 0);
        let revoked: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM auth_sessions WHERE user_id = $1 AND revoked_at IS NOT NULL",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(revoked, 1, "the session of {id} is revoked");
    }
    for id in [YOUNG_UNCONFIRMED, OLD_CONFIRMED] {
        assert!(exists(&pool, id).await, "{id} stays");
        assert_eq!(count(&pool, Table::Passkeys, id).await, 1);
        assert_eq!(count(&pool, Table::Social, id).await, 1);
        let revoked: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM auth_sessions WHERE user_id = $1 AND revoked_at IS NOT NULL",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(revoked, 0);
    }
    let events: Vec<(String, String)> = sqlx::query_as(
        "SELECT event_type, record_key FROM outbox_messages WHERE event_type = 'user.deleted' \
         ORDER BY record_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        events,
        [
            ("user.deleted".to_owned(), OLD_UNCONFIRMED.to_owned()),
            ("user.deleted".to_owned(), OLD_WITH_PASSKEY.to_owned()),
        ]
    );
    let credentials_revoked =
        PgAccessTokenRepository::new(pool.clone(), Arc::new(FakeClock::at(now())))
            .find(&TokenId::parse("access-old").unwrap())
            .await
            .unwrap()
            .unwrap()
            .revoked;
    assert!(
        credentials_revoked,
        "the OAuth credentials of the user are revoked"
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_run_finds_nothing_and_an_empty_database_is_fine(pool: PgPool) {
    user(&pool, OLD_UNCONFIRMED, false, MUCH_OLDER).await;
    let reaper = reaper(&pool);

    assert_eq!(reaper.reap(now(), TTL).await.unwrap(), 1);
    assert_eq!(reaper.reap(now(), TTL).await.unwrap(), 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_account_created_by_a_registration_gets_its_creation_time_from_the_database(
    pool: PgPool,
) {
    let users = PgUserRepository::new(pool.clone());
    users
        .save(&User::restore(record(OLD_UNCONFIRMED, "new@example.com")))
        .await
        .unwrap();

    let recent: bool = sqlx::query_scalar(
        "SELECT created_at > now() - interval '1 minute' FROM users WHERE id = $1",
    )
    .bind(uuid::Uuid::parse_str(OLD_UNCONFIRMED).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(recent);
    let mut again = record(OLD_UNCONFIRMED, "new@example.com");
    again.initials = "ZZ".to_owned();
    users.save(&User::restore(again)).await.unwrap();
    let still_recent: bool = sqlx::query_scalar(
        "SELECT created_at > now() - interval '1 minute' FROM users WHERE id = $1",
    )
    .bind(uuid::Uuid::parse_str(OLD_UNCONFIRMED).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        still_recent,
        "a write of the user does not move the creation time"
    );
}
