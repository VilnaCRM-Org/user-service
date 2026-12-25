use std::sync::Arc;

use async_trait::async_trait;
use shared_domain::BoxError;
use shared_domain::port::kv::KeyValueStore;
use shared_domain::port::outbox::OutboxMessage;
use shared_infrastructure::persistence::MIGRATOR;
use shared_infrastructure::valkey::ValkeyStore;
use sqlx::{PgPool, Row as _};
use user_domain::deletion::{
    AccountRemoval, AccountRemovalError, AccountRemover as _, DeletionTransaction,
    UserDeletionCleanup,
};
use user_domain::session::{PendingTwoFactor, SessionStore as _};
use user_domain::two_factor::{RecoveryCode, TwoFactorEnrollment as _};
use user_domain::user::{User, UserRepository as _};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::cache::keys::{email_key, id_key};
use user_infrastructure::persistence::{
    PgAccountRemover, PgDeletionTransaction, PgSessionStore, PgUserRepository,
};

use crate::sessions::{session, token};
use crate::support::{at, id, user, valkey_settings};
use crate::two_factor_enrollment::enrollment;

const EMAIL: &str = "ann@example.com";

struct Stack {
    store: Arc<ValkeyStore>,
    users: PgUserRepository,
    remover: PgAccountRemover,
}

fn stack(pool: PgPool) -> Stack {
    let store = Arc::new(ValkeyStore::new(valkey_settings()).unwrap());
    let users = PgUserRepository::new(pool.clone());
    let port: Arc<dyn KeyValueStore> = Arc::<ValkeyStore>::clone(&store);
    let cached = CachedUserRepository::new(Arc::new(users.clone()), port);
    Stack {
        store,
        users,
        remover: PgAccountRemover::new(pool, cached),
    }
}

fn message(number: u128) -> OutboxMessage {
    OutboxMessage {
        id: id(number),
        topic: "user.events.v1".to_owned(),
        key: id(1).to_string(),
        event_type: "user.deleted".to_owned(),
        payload: r#"{"type":"user.deleted"}"#.to_owned(),
        occurred_at: at(5),
    }
}

fn removal(user: User) -> AccountRemoval {
    AccountRemoval {
        user,
        revoked_at: at(50),
        outbox: vec![message(900)],
    }
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let statement = match table {
        "marker" => "SELECT count(*) AS n FROM marker",
        "outbox_messages" => "SELECT count(*) AS n FROM outbox_messages",
        "pending_two_factor" => "SELECT count(*) AS n FROM pending_two_factor",
        "recovery_codes" => "SELECT count(*) AS n FROM recovery_codes",
        "users" => "SELECT count(*) AS n FROM users",
        other => panic!("no counter for {other}"),
    };
    sqlx::query(statement)
        .fetch_one(pool)
        .await
        .unwrap()
        .get("n")
}

/// A user with a session, a refresh token, a pending step and recovery codes.
async fn populated(pool: &PgPool, number: u128, email: &str) -> User {
    let owner = user(number, email);
    let owner_id = owner.id().to_string();
    PgUserRepository::new(pool.clone())
        .save(&owner)
        .await
        .unwrap();
    let sessions = PgSessionStore::new(pool.clone());
    sessions
        .insert_session(&session(&format!("s{number}"), &owner_id))
        .await
        .unwrap();
    sessions
        .insert_refresh_token(&token(
            &format!("t{number}"),
            &format!("s{number}"),
            &owner_id,
            if number == 1 { 'a' } else { 'b' },
        ))
        .await
        .unwrap();
    sessions
        .save_pending_two_factor(&PendingTwoFactor::begin(
            format!("p{number}"),
            owner_id.clone(),
            at(1),
        ))
        .await
        .unwrap();
    enrollment(pool)
        .replace_codes(
            &owner,
            &[RecoveryCode::new(
                format!("c{number}"),
                owner_id.clone(),
                format!("hash{number}"),
            )],
        )
        .await
        .unwrap();
    owner
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_removal_deletes_the_user_revokes_the_sessions_and_writes_the_event(pool: PgPool) {
    let stack = stack(pool.clone());
    let owner = populated(&pool, 1, EMAIL).await;
    let other = populated(&pool, 2, "bob@example.com").await;
    stack
        .store
        .set(&id_key(id(1)), "cached", std::time::Duration::from_secs(60))
        .await
        .unwrap();
    stack
        .store
        .set(
            &email_key(EMAIL),
            "cached",
            std::time::Duration::from_secs(60),
        )
        .await
        .unwrap();

    stack.remover.remove(&removal(owner), &[]).await.unwrap();

    assert!(
        stack
            .users
            .find_by_id(&id(1).to_string())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        stack
            .users
            .find_by_id(&other.id().to_string())
            .await
            .unwrap()
            .is_some()
    );
    let sessions = PgSessionStore::new(pool.clone());
    let revoked = sessions.find_session("s1", at(60)).await.unwrap().unwrap();
    assert_eq!(revoked.revoked_at, Some(at(50)));
    let untouched = sessions.find_session("s2", at(60)).await.unwrap().unwrap();
    assert_eq!(untouched.revoked_at, None);
    assert_eq!(count(&pool, "pending_two_factor").await, 1);
    assert_eq!(count(&pool, "recovery_codes").await, 1);
    let outbox = sqlx::query("SELECT topic, record_key, event_type FROM outbox_messages")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].get::<String, _>("event_type"), "user.deleted");
    assert_eq!(outbox[0].get::<String, _>("record_key"), id(1).to_string());
    assert!(stack.store.get(&id_key(id(1))).await.unwrap().is_none());
    assert!(stack.store.get(&email_key(EMAIL)).await.unwrap().is_none());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_refresh_tokens_of_the_user_are_revoked_too(pool: PgPool) {
    let stack = stack(pool.clone());
    let owner = populated(&pool, 1, EMAIL).await;

    stack.remover.remove(&removal(owner), &[]).await.unwrap();

    let row =
        sqlx::query("SELECT revoked_at, revoked_reason FROM auth_refresh_tokens WHERE id = 't1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        row.get::<Option<time::OffsetDateTime>, _>("revoked_at")
            .is_some()
    );
    assert_eq!(
        row.get::<Option<String>, _>("revoked_reason").as_deref(),
        Some("user_initiated")
    );
}

#[derive(Debug)]
struct Marking {
    fail: bool,
}

#[async_trait]
impl UserDeletionCleanup for Marking {
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let postgres =
            PgDeletionTransaction::of(transaction).ok_or("not a PostgreSQL transaction")?;
        sqlx::query("INSERT INTO marker (user_id) VALUES ($1)")
            .bind(user.id().to_string())
            .execute(postgres.connection())
            .await?;
        if self.fail {
            Err("cleanup failed".into())
        } else {
            Ok(())
        }
    }
}

async fn with_marker_table(pool: &PgPool) {
    sqlx::query("CREATE TABLE marker (user_id TEXT NOT NULL)")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_registered_cleanup_runs_in_the_transaction_of_the_removal(pool: PgPool) {
    let stack = stack(pool.clone());
    with_marker_table(&pool).await;
    let owner = populated(&pool, 1, EMAIL).await;
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(Marking { fail: false })];

    stack
        .remover
        .remove(&removal(owner), &cleanups)
        .await
        .unwrap();

    assert_eq!(count(&pool, "marker").await, 1);
    assert!(
        stack
            .users
            .find_by_id(&id(1).to_string())
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failing_cleanup_rolls_the_whole_removal_back(pool: PgPool) {
    let stack = stack(pool.clone());
    with_marker_table(&pool).await;
    let owner = populated(&pool, 1, EMAIL).await;
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![Arc::new(Marking { fail: true })];

    let error = stack
        .remover
        .remove(&removal(owner), &cleanups)
        .await
        .unwrap_err();

    assert!(matches!(error, AccountRemovalError::Cleanup(_)));
    assert_eq!(count(&pool, "marker").await, 0);
    assert_eq!(count(&pool, "outbox_messages").await, 0);
    assert!(
        stack
            .users
            .find_by_id(&id(1).to_string())
            .await
            .unwrap()
            .is_some()
    );
    let session = PgSessionStore::new(pool.clone())
        .find_session("s1", at(60))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(session.revoked_at, None);
    assert_eq!(count(&pool, "recovery_codes").await, 1);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_failing_outbox_write_rolls_the_removal_back(pool: PgPool) {
    let stack = stack(pool.clone());
    let owner = populated(&pool, 1, EMAIL).await;
    let mut broken = removal(owner);
    broken.outbox = vec![OutboxMessage {
        topic: "a\0b".to_owned(),
        ..message(900)
    }];

    let error = stack.remover.remove(&broken, &[]).await.unwrap_err();

    assert!(matches!(error, AccountRemovalError::Unavailable));
    assert!(
        stack
            .users
            .find_by_id(&id(1).to_string())
            .await
            .unwrap()
            .is_some()
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_user_that_is_gone_is_reported_and_writes_nothing(pool: PgPool) {
    let stack = stack(pool.clone());

    let error = stack
        .remover
        .remove(&removal(user(1, EMAIL)), &[])
        .await
        .unwrap_err();

    assert!(matches!(error, AccountRemovalError::Gone));
    assert_eq!(count(&pool, "outbox_messages").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_closed_pool_is_unavailable(pool: PgPool) {
    let stack = stack(pool.clone());
    let owner = populated(&pool, 1, EMAIL).await;
    pool.close().await;

    let error = stack
        .remover
        .remove(&removal(owner), &[])
        .await
        .unwrap_err();

    assert!(matches!(error, AccountRemovalError::Unavailable));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_table_that_cannot_be_cleaned_is_unavailable_and_keeps_the_user(pool: PgPool) {
    let stack = stack(pool.clone());
    let owner = populated(&pool, 1, EMAIL).await;
    sqlx::query("DROP TABLE recovery_codes")
        .execute(&pool)
        .await
        .unwrap();

    let error = stack
        .remover
        .remove(&removal(owner), &[])
        .await
        .unwrap_err();

    assert!(matches!(error, AccountRemovalError::Unavailable));
    assert_eq!(count(&pool, "users").await, 1);
    assert_eq!(count(&pool, "outbox_messages").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_commit_that_the_database_refuses_leaves_the_user_in_place(pool: PgPool) {
    let stack = stack(pool.clone());
    let owner = populated(&pool, 1, EMAIL).await;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_at_commit() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'refused at commit'; END $$; \
         CREATE CONSTRAINT TRIGGER refuse_at_commit AFTER INSERT ON outbox_messages \
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION refuse_at_commit();",
    )
    .execute(&pool)
    .await
    .unwrap();

    let error = stack
        .remover
        .remove(&removal(owner), &[])
        .await
        .unwrap_err();

    assert!(matches!(error, AccountRemovalError::Unavailable));
    assert_eq!(count(&pool, "users").await, 1);
    assert_eq!(count(&pool, "outbox_messages").await, 0);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn of_two_parallel_removals_exactly_one_writes_the_event(pool: PgPool) {
    let stack = stack(pool.clone());
    let owner = populated(&pool, 1, EMAIL).await;
    let twin = user(1, EMAIL);
    let (first, second) = (removal(owner), removal(twin));

    let (one, two) = tokio::join!(
        stack.remover.remove(&first, &[]),
        stack.remover.remove(&second, &[])
    );

    let outcomes = [one.is_ok(), two.is_ok()];
    assert_eq!(
        outcomes.iter().filter(|ok| **ok).count(),
        1,
        "{one:?} {two:?}"
    );
    assert_eq!(count(&pool, "outbox_messages").await, 1);
}

/// Waits until a backend of this database waits for a lock, which is the proof that the removal has
/// reached the user row that the test holds; no sleep guesses how long that takes.
async fn wait_until_a_backend_waits_for_a_lock(pool: &PgPool) {
    for _ in 0..400 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting > 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("no backend waited for a lock within 10 seconds");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn rows_that_a_writer_commits_while_the_removal_waits_for_the_user_row_are_removed_too(
    pool: PgPool,
) {
    let stack = stack(pool.clone());
    let owner = populated(&pool, 1, EMAIL).await;
    let owner_id = owner.id().to_string();
    let mut writer = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE")
        .bind(owner.id().as_uuid())
        .execute(&mut *writer)
        .await
        .unwrap();
    let remover = stack.remover.clone();
    let removing = tokio::spawn(async move { remover.remove(&removal(owner), &[]).await });
    wait_until_a_backend_waits_for_a_lock(&pool).await;
    assert!(
        !removing.is_finished(),
        "the removal waits for the row lock"
    );

    sqlx::query(
        "INSERT INTO pending_two_factor (id, user_id, created_at, expires_at) \
         VALUES ('late-pending', $1, now(), now() + interval '1 hour')",
    )
    .bind(&owner_id)
    .execute(&mut *writer)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO recovery_codes (id, user_id, code_hash) VALUES ('late-code', $1, 'hash')",
    )
    .bind(&owner_id)
    .execute(&mut *writer)
    .await
    .unwrap();
    writer.commit().await.unwrap();

    removing.await.unwrap().unwrap();
    assert_eq!(count(&pool, "users").await, 0);
    assert_eq!(count(&pool, "pending_two_factor").await, 0);
    assert_eq!(count(&pool, "recovery_codes").await, 0);
}

/// The last cleanup of a removal that the test holds open: every session and token is revoked and
/// nothing is committed yet.
#[derive(Debug, Default)]
struct HeldCommit {
    reached: tokio::sync::Notify,
    released: tokio::sync::Notify,
}

#[async_trait]
impl UserDeletionCleanup for HeldCommit {
    async fn cleanup(
        &self,
        _transaction: &mut dyn DeletionTransaction,
        _user: &User,
    ) -> Result<(), BoxError> {
        self.reached.notify_one();
        self.released.notified().await;
        Ok(())
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_session_refresh_that_overlaps_a_removal_stores_no_token(pool: PgPool) {
    let stack = stack(pool.clone());
    let owner = populated(&pool, 1, EMAIL).await;
    let owner_id = owner.id().to_string();
    let held = Arc::new(HeldCommit::default());
    let cleanup: Arc<HeldCommit> = Arc::clone(&held);
    let cleanups: Vec<Arc<dyn UserDeletionCleanup>> = vec![cleanup];
    let remover = stack.remover.clone();
    let removing = tokio::spawn(async move { remover.remove(&removal(owner), &cleanups).await });
    held.reached.notified().await;

    let sessions = PgSessionStore::new(pool.clone());
    let successor = token("t2", "s1", &owner_id, 'c');
    let original = token("t1", "s1", &owner_id, 'a');
    let rotating = tokio::spawn(async move {
        sessions
            .rotate_refresh_token(&original.token_hash, &successor, at(10))
            .await
    });
    wait_until_a_backend_waits_for_a_lock(&pool).await;
    held.released.notify_one();

    removing.await.unwrap().unwrap();
    assert!(!rotating.await.unwrap().unwrap(), "the token was rotated");
    let live: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_refresh_tokens WHERE revoked_at IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(live, 0);
}

#[test]
fn a_transaction_of_another_adapter_is_not_a_postgres_transaction() {
    struct Foreign;
    impl DeletionTransaction for Foreign {
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    assert!(PgDeletionTransaction::of(&mut Foreign).is_none());
}
