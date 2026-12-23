use std::sync::Arc;

use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::MIGRATOR;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use user_domain::deletion::{AccountRemoval, AccountRemover as _, UserDeletionCleanup};
use user_domain::passkey::{
    Backup, GuardedSave, PasskeyCredential, PasskeyCredentialStore as _, PasskeyRecord,
    PasskeyStoreError,
};
use user_domain::user::UserRepository as _;
use user_infrastructure::persistence::{
    PasskeyCredentialsCleanup, PasskeyCredentialsReset, PgAccountRemover, PgPasskeyCredentials,
    PgUserRepository,
};

use crate::support::{WRITERS, at, busy_pool, id, user};

fn record(credential_id: &str, sign_count: u32) -> PasskeyRecord {
    PasskeyRecord {
        credential_id: credential_id.to_owned(),
        public_key: vec![0xA5, 0x01, 0x02],
        sign_count,
        transports: vec!["internal".to_owned(), "hybrid".to_owned()],
        aaguid: uuid::Uuid::from_u128(7),
        attestation_type: "none".to_owned(),
        backup: Backup {
            eligible: true,
            status: false,
        },
        uv_initialized: true,
        user_handle: b"user-handle".to_vec(),
    }
}

fn credential(number: &str, user_id: &str, seconds: u64) -> PasskeyCredential {
    PasskeyCredential::register(
        format!("id-{number}"),
        user_id.to_owned(),
        record(&format!("cred-{number}"), 0),
        " Laptop ",
        at(seconds),
    )
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_credential_reads_back_as_it_was_saved(pool: PgPool) {
    let store = PgPasskeyCredentials::new(pool);
    let saved = credential("1", "u1", 0);

    assert!(store.save(&saved).await.unwrap());

    assert_eq!(saved.label, "Laptop");
    assert_eq!(
        store.find_by_credential_id("cred-1").await.unwrap(),
        Some(saved)
    );
    assert_eq!(store.find_by_credential_id("cred-2").await.unwrap(), None);
    assert!(store.exists_by_credential_id("cred-1").await.unwrap());
    assert!(!store.exists_by_credential_id("cred-2").await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_second_credential_with_the_same_credential_id_is_refused(pool: PgPool) {
    let store = PgPasskeyCredentials::new(pool);
    store.save(&credential("1", "u1", 0)).await.unwrap();
    let mut twin = credential("2", "u2", 1);
    twin.record.credential_id = "cred-1".to_owned();

    assert!(!store.save(&twin).await.unwrap());

    assert_eq!(store.find_by_user_id("u2").await.unwrap(), vec![]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_credentials_of_a_user_come_oldest_first(pool: PgPool) {
    let store = PgPasskeyCredentials::new(pool);
    store.save(&credential("2", "u1", 20)).await.unwrap();
    store.save(&credential("1", "u1", 10)).await.unwrap();
    store.save(&credential("3", "u2", 5)).await.unwrap();

    let found = store.find_by_user_id("u1").await.unwrap();

    let ids: Vec<&str> = found.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["id-1", "id-2"]);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_usage_is_recorded_only_from_the_expected_counter(pool: PgPool) {
    let store = PgPasskeyCredentials::new(pool);
    let saved = credential("1", "u1", 0);
    store.save(&saved).await.unwrap();
    let expected = saved.record.usage();
    let mut advanced = record("cred-1", 5);
    advanced.backup.status = true;
    let used = saved.clone().used(advanced, at(30));

    assert!(store.record_usage(&used, expected).await.unwrap());
    assert!(!store.record_usage(&used, expected).await.unwrap());

    let stored = store
        .find_by_credential_id("cred-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.record.sign_count, 5);
    assert!(stored.record.backup.status);
    assert_eq!(stored.last_used_at, Some(at(30)));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_two_sign_ins_from_one_counter_only_one_advances_it(pool: PgPool) {
    let store = PgPasskeyCredentials::new(pool);
    let saved = credential("1", "u1", 0);
    store.save(&saved).await.unwrap();
    let expected = saved.record.usage();
    let first = saved.clone().used(record("cred-1", 1), at(1));
    let second = saved.used(record("cred-1", 2), at(2));

    let (a, b) = tokio::join!(
        store.record_usage(&first, expected),
        store.record_usage(&second, expected)
    );

    assert_ne!(a.unwrap(), b.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_eight_parallel_sign_ins_from_one_counter_exactly_one_advances_it(
    options: PgPoolOptions,
    connect: PgConnectOptions,
) {
    let store = PgPasskeyCredentials::new(busy_pool(options, connect).await);
    let saved = credential("1", "u1", 0);
    store.save(&saved).await.unwrap();
    let expected = saved.record.usage();

    let mut tasks = tokio::task::JoinSet::new();
    for writer in 1..=WRITERS {
        let store = store.clone();
        let used = saved
            .clone()
            .used(record("cred-1", u32::try_from(writer).unwrap()), at(10));
        tasks.spawn(async move { store.record_usage(&used, expected).await });
    }
    let results = tasks.join_all().await;

    let winners = results
        .into_iter()
        .filter(|result| *result.as_ref().unwrap())
        .count();
    assert_eq!(winners, 1);
    let stored = store
        .find_by_credential_id("cred-1")
        .await
        .unwrap()
        .unwrap();
    assert!((1..=8).contains(&stored.record.sign_count));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_credential_is_deleted_once(pool: PgPool) {
    let store = PgPasskeyCredentials::new(pool);
    store.save(&credential("1", "u1", 0)).await.unwrap();

    assert!(store.delete("id-1").await.unwrap());
    assert!(!store.delete("id-1").await.unwrap());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_credentials_of_a_user_are_deleted_and_those_of_others_stay(pool: PgPool) {
    let store = PgPasskeyCredentials::new(pool);
    store.save(&credential("1", "u1", 0)).await.unwrap();
    store.save(&credential("2", "u1", 1)).await.unwrap();
    store.save(&credential("3", "u2", 2)).await.unwrap();

    assert_eq!(store.delete_by_user_id("u1").await.unwrap(), 2);

    assert_eq!(store.find_by_user_id("u1").await.unwrap(), vec![]);
    assert_eq!(store.find_by_user_id("u2").await.unwrap().len(), 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_credential_imported_from_a_php_row_is_stored_and_read_back(pool: PgPool) {
    let store = PgPasskeyCredentials::new(pool);
    let imported = PasskeyCredential::register(
        "php-1".to_owned(),
        "u1".to_owned(),
        record("php-cred", 9),
        "",
        at(3),
    );

    store.save(&imported).await.unwrap();

    let stored = store
        .find_by_credential_id("php-cred")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.label, "Passkey");
    assert_eq!(stored.record, imported.record);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_removal_of_an_account_removes_its_passkeys(pool: PgPool) {
    let owner = user(1, "ann@example.com");
    let owner_id = owner.id().to_string();
    PgUserRepository::new(pool.clone())
        .save(&owner)
        .await
        .unwrap();
    let store = PgPasskeyCredentials::new(pool.clone());
    store.save(&credential("1", &owner_id, 0)).await.unwrap();
    store.save(&credential("2", "other", 0)).await.unwrap();
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(PasskeyCredentialsCleanup)];
    let removal = AccountRemoval {
        user: owner,
        revoked_at: at(50),
        outbox: vec![OutboxMessage {
            id: id(900),
            topic: "user.events.v1".to_owned(),
            key: owner_id.clone(),
            event_type: "user.deleted".to_owned(),
            payload: "{}".to_owned(),
            occurred_at: at(5),
        }],
    };

    let remover = removal_stack(&pool);
    remover.remove(&removal, &cleanups).await.unwrap();

    assert_eq!(store.find_by_user_id(&owner_id).await.unwrap(), vec![]);
    assert_eq!(store.find_by_user_id("other").await.unwrap().len(), 1);
}

fn removal_stack(pool: &PgPool) -> PgAccountRemover {
    use shared_domain::port::kv::KeyValueStore;
    use shared_infrastructure::valkey::ValkeyStore;
    use user_infrastructure::cache::CachedUserRepository;

    let store: Arc<dyn KeyValueStore> =
        Arc::new(ValkeyStore::new(crate::support::valkey_settings()).unwrap());
    let cached = CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), store);
    PgAccountRemover::new(pool.clone(), cached)
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_reset_of_a_password_removes_the_passkeys_of_that_user_only(pool: PgPool) {
    use user_domain::password_reset::{CredentialResetHook, PasswordResetConfirmer as _};

    let stack = crate::password_reset_confirmation::stack(&pool);
    let owner = crate::password_reset_confirmation::populated(&pool).await;
    let owner_id = owner.id().to_string();
    let store = PgPasskeyCredentials::new(pool.clone());
    store.save(&credential("1", &owner_id, 0)).await.unwrap();
    store.save(&credential("2", "other", 0)).await.unwrap();
    let hooks: Vec<Arc<dyn CredentialResetHook>> = vec![Arc::new(PasskeyCredentialsReset)];

    stack
        .confirmer
        .confirm(
            &crate::password_reset_confirmation::confirmation(owner, 'a', 10),
            &hooks,
        )
        .await
        .unwrap();

    assert_eq!(store.find_by_user_id(&owner_id).await.unwrap(), vec![]);
    assert_eq!(store.find_by_user_id("other").await.unwrap().len(), 1);
}

struct Foreign;

impl user_domain::password_reset::ResetTransaction for Foreign {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl user_domain::deletion::DeletionTransaction for Foreign {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[tokio::test]
async fn the_hooks_refuse_a_transaction_of_another_adapter() {
    use user_domain::password_reset::CredentialResetHook as _;

    let owner = user(1, "ann@example.com");

    let reset = PasskeyCredentialsReset.reset(&mut Foreign, &owner).await;
    let cleanup = PasskeyCredentialsCleanup
        .cleanup(&mut Foreign, &owner)
        .await;

    assert!(reset.is_err());
    assert!(cleanup.is_err());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_closed_pool_is_an_unavailable_store(pool: PgPool) {
    let store = PgPasskeyCredentials::new(pool.clone());
    let saved = credential("1", "u1", 0);
    let expected = saved.record.usage();
    pool.close().await;

    assert_eq!(store.save(&saved).await, Err(PasskeyStoreError));
    assert_eq!(
        store.save_if_password(&saved, "hash").await,
        Err(PasskeyStoreError)
    );
    assert_eq!(
        store.record_usage(&saved, expected).await,
        Err(PasskeyStoreError)
    );
    assert_eq!(store.delete("cred-1").await, Err(PasskeyStoreError));
    assert_eq!(store.delete_by_user_id("u1").await, Err(PasskeyStoreError));
    assert_eq!(
        store.find_by_credential_id("cred-1").await,
        Err(PasskeyStoreError)
    );
    assert_eq!(store.find_by_user_id("u1").await, Err(PasskeyStoreError));
    assert_eq!(
        store.exists_by_credential_id("cred-1").await,
        Err(PasskeyStoreError)
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_guarded_save_stores_only_for_the_password_that_was_read(pool: PgPool) {
    let users = PgUserRepository::new(pool.clone());
    let owner = user(1, "ann@example.com");
    users.save(&owner).await.unwrap();
    let store = PgPasskeyCredentials::new(pool);
    let first = credential("1", &owner.id().to_string(), 0);
    let mut twin = credential("2", &owner.id().to_string(), 1);
    twin.record.credential_id = "cred-1".to_owned();

    assert_eq!(
        store.save_if_password(&first, "another").await,
        Ok(GuardedSave::PasswordChanged)
    );
    assert_eq!(
        store.save_if_password(&first, owner.password_hash()).await,
        Ok(GuardedSave::Stored)
    );
    assert_eq!(
        store.save_if_password(&twin, owner.password_hash()).await,
        Ok(GuardedSave::Taken)
    );
}
