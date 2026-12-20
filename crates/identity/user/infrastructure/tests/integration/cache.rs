use std::sync::Arc;

use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::valkey::ValkeyStore;
use sqlx::PgPool;
use user_domain::user::{UserRepository as _, UserRepositoryError};
use user_infrastructure::cache::keys::{email_key, id_key};
use user_infrastructure::cache::{CachedUserReads, CachedUserRepository};
use user_infrastructure::persistence::PgUserRepository;

use crate::support::{dead_valkey_settings, id, user, valkey_settings};

struct Stack {
    store: Arc<ValkeyStore>,
    postgres: PgUserRepository,
    cached: CachedUserRepository,
    reads: CachedUserReads,
}

/// A repository over the database of the test and the Valkey of the stack, with the keys of the
/// user `number` removed so that the test starts from nothing.
async fn stack(pool: PgPool, number: u128, emails: &[&str]) -> Stack {
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    store.delete(&id_key(id(number))).await.unwrap();
    for email in emails {
        store.delete(&email_key(email)).await.unwrap();
    }
    let postgres = PgUserRepository::new(pool);
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&store);
    let cached = CachedUserRepository::new(Arc::new(postgres.clone()), port);
    let reads = cached.reading(Arc::new(postgres.clone()));
    Stack {
        store,
        postgres,
        cached,
        reads,
    }
}

async fn has_key(store: &ValkeyStore, key: &str) -> bool {
    store.get(key).await.unwrap().is_some()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn reads_fill_both_keys_and_a_cached_read_survives_the_row(pool: PgPool) {
    let s = stack(pool, 101, &["cache-read@example.com"]).await;
    s.postgres
        .save(&user(101, "cache-read@example.com"))
        .await
        .unwrap();

    let by_id = s.reads.find_by_id(&id(101).to_string()).await.unwrap();
    let by_email = s
        .reads
        .find_by_email("cache-read@example.com")
        .await
        .unwrap();
    s.postgres
        .delete(&user(101, "cache-read@example.com"))
        .await
        .unwrap();
    let still_cached = s.reads.find_by_id(&id(101).to_string()).await.unwrap();

    assert!(by_id.is_some());
    assert!(by_email.is_some());
    assert!(has_key(&s.store, &id_key(id(101))).await);
    assert!(has_key(&s.store, &email_key("cache-read@example.com")).await);
    let still_cached = still_cached.unwrap();
    assert_eq!(still_cached.email(), "cache-read@example.com");
    assert_eq!(still_cached.password_hash(), "");
    let text = s.store.get(&id_key(id(101))).await.unwrap().unwrap();
    assert!(!text.contains("password_hash"));
    assert!(!text.contains("two_factor_secret"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn an_update_forgets_both_keys_and_the_key_of_the_previous_address(pool: PgPool) {
    let s = stack(pool, 102, &["before@example.com", "after@example.com"]).await;
    s.cached
        .save(&user(102, "before@example.com"))
        .await
        .unwrap();
    s.reads.find_by_id(&id(102).to_string()).await.unwrap();
    s.reads.find_by_email("before@example.com").await.unwrap();

    s.cached
        .save(&user(102, "after@example.com"))
        .await
        .unwrap();

    assert!(!has_key(&s.store, &id_key(id(102))).await);
    assert!(!has_key(&s.store, &email_key("before@example.com")).await);
    let fresh = s
        .reads
        .find_by_id(&id(102).to_string())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fresh.email(), "after@example.com");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_delete_forgets_both_keys(pool: PgPool) {
    let s = stack(pool, 103, &["delete@example.com"]).await;
    s.cached
        .save(&user(103, "delete@example.com"))
        .await
        .unwrap();
    s.reads.find_by_id(&id(103).to_string()).await.unwrap();
    s.reads.find_by_email("delete@example.com").await.unwrap();

    s.cached
        .delete(&user(103, "delete@example.com"))
        .await
        .unwrap();

    assert!(!has_key(&s.store, &id_key(id(103))).await);
    assert!(!has_key(&s.store, &email_key("delete@example.com")).await);
    assert!(
        s.reads
            .find_by_id(&id(103).to_string())
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_duplicate_on_save_reaches_the_caller_through_the_cache(pool: PgPool) {
    let s = stack(pool, 104, &["dup@example.com"]).await;
    s.cached.save(&user(104, "dup@example.com")).await.unwrap();

    let refused = s
        .cached
        .save(&user(105, "DUP@example.com"))
        .await
        .unwrap_err();

    assert!(matches!(
        refused,
        UserRepositoryError::DuplicateEmail { .. }
    ));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn when_valkey_is_down_postgresql_answers(pool: PgPool) {
    let postgres = PgUserRepository::new(pool);
    let dead: Arc<dyn KeyValueStore> = Arc::new(ValkeyStore::new(dead_valkey_settings()).unwrap());
    let cached = CachedUserRepository::new(Arc::new(postgres), dead);

    cached.save(&user(106, "down@example.com")).await.unwrap();
    let by_id = cached.find_by_id(&id(106).to_string()).await.unwrap();
    let by_email = cached.find_by_email("down@example.com").await.unwrap();
    cached.delete(&user(106, "down@example.com")).await.unwrap();

    assert!(by_id.is_some());
    assert!(by_email.is_some());
    assert!(
        cached
            .find_by_id(&id(106).to_string())
            .await
            .unwrap()
            .is_none()
    );
}
