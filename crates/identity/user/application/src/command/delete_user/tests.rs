use crate::audit::doubles::assert_refused;
use crate::command::sign_in::doubles::RecordedAudit;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde_json::Value;
use shared_domain::{BoxError, Command as _, CommandHandler as _};
use test_support::account_removal::{FakeAccountRemover, FakeTransaction};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::log::LogRecorder;
use test_support::object_store::FakeObjectStore;
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::deletion::{DeletionTransaction, UserDeletionCleanup};
use user_domain::user::{AvatarKey, User, UserRepository as _};

use user_domain::user::UserRecord;

use super::{DeleteUser, DeleteUserHandler, DeleteUserPorts, UserDeletionError};
use crate::command::two_factor::doubles::{CLIENT, CODE, ENCRYPTED, MemoryStore, SESSION_ID};
use crate::deletion::UserDeletionCleanups;
use crate::step_up::doubles::{recent, step_up};
use crate::step_up::{StepUp, StepUpError};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";
const MISSING: &str = "8be90127-9840-4235-a6da-39b8debfb222";
const TOPIC: &str = "user.events.v1";

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_hours(500_000))
        .unwrap()
}

fn users() -> Arc<InMemoryUsers> {
    Arc::new(
        InMemoryUsers::new()
            .with(record(OWNER, "owner@example.com"))
            .with(record(OTHER, "other@example.com")),
    )
}

fn handler_over(
    users: Arc<InMemoryUsers>,
    remover: Arc<FakeAccountRemover>,
    cleanups: UserDeletionCleanups,
    at: SystemTime,
) -> DeleteUserHandler {
    handler_with_store(
        users,
        remover,
        cleanups,
        at,
        Arc::new(FakeObjectStore::new()),
    )
}

fn handler_with_store(
    users: Arc<InMemoryUsers>,
    remover: Arc<FakeAccountRemover>,
    cleanups: UserDeletionCleanups,
    at: SystemTime,
    store: Arc<FakeObjectStore>,
) -> DeleteUserHandler {
    handler_stepped((users, remover), cleanups, at, store, recent())
}

fn handler_stepped(
    (users, remover): (Arc<InMemoryUsers>, Arc<FakeAccountRemover>),
    cleanups: UserDeletionCleanups,
    at: SystemTime,
    store: Arc<FakeObjectStore>,
    step_up: StepUp,
) -> DeleteUserHandler {
    DeleteUserHandler::new(DeleteUserPorts {
        users,
        remover,
        step_up,
        cleanups,
        store,
        clock: Arc::new(FakeClock::at(at)),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        events_topic: TOPIC.to_owned(),
        audit: Arc::new(RecordedAudit::default()),
    })
}

fn handler(users: &Arc<InMemoryUsers>) -> (DeleteUserHandler, Arc<FakeAccountRemover>) {
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(users)));
    (
        handler_over(
            Arc::clone(users),
            Arc::clone(&remover),
            UserDeletionCleanups::new(),
            now(),
        ),
        remover,
    )
}

fn owner() -> Principal {
    Principal::new(
        OWNER.to_owned(),
        Some(SESSION_ID.to_owned()),
        vec![ROLE_USER.to_owned()],
    )
}

fn command(id: &str, caller: Option<Principal>) -> DeleteUser {
    DeleteUser {
        id: id.to_owned(),
        caller,
        two_factor_code: None,
        client_address: CLIENT.to_owned(),
    }
}

async fn stored(users: &InMemoryUsers, id: &str) -> bool {
    users.find_by_id(id).await.unwrap().is_some()
}

#[test]
fn the_command_has_its_bus_name() {
    assert_eq!(DeleteUser::NAME, "DeleteUser");
}

#[tokio::test]
async fn the_owner_deletes_the_own_account_and_the_event_goes_to_the_outbox() {
    let users = users();
    let (handler, remover) = handler(&users);

    handler.handle(command(OWNER, Some(owner()))).await.unwrap();

    assert!(!stored(&users, OWNER).await);
    assert!(stored(&users, OTHER).await);
    let recorded = remover.removed();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].user_id, OWNER);
    assert_eq!(recorded[0].revoked_at, now());
    let [message] = recorded[0].outbox.as_slice() else {
        panic!("one event expected");
    };
    assert_eq!(message.topic, TOPIC);
    assert_eq!(message.key, OWNER);
    assert_eq!(message.event_type, "user.deleted");
    assert_eq!(message.occurred_at, now());
    let envelope: Value = serde_json::from_str(&message.payload).unwrap();
    assert_eq!(envelope["type"], "user.deleted");
    assert_eq!(envelope["data"]["userId"], OWNER);
    assert_eq!(envelope["data"]["avatarKey"], Value::Null);
    assert!(!message.payload.contains("owner@example.com"));
}

#[tokio::test]
async fn the_event_carries_the_key_of_the_avatar_for_its_subscriber() {
    let mut account = record(OWNER, "owner@example.com");
    account.avatar_key = Some(AvatarKey::parse("0123456789abcdef0123456789abcdef.webp").unwrap());
    let users = Arc::new(InMemoryUsers::new().with(account));
    let (handler, remover) = handler(&users);

    handler.handle(command(OWNER, Some(owner()))).await.unwrap();

    let recorded = remover.removed();
    let envelope: Value = serde_json::from_str(&recorded[0].outbox[0].payload).unwrap();
    assert_eq!(
        envelope["data"]["avatarKey"],
        "0123456789abcdef0123456789abcdef.webp"
    );
}

const AVATAR: &str = "0123456789abcdef0123456789abcdef.webp";

fn user_with_avatar() -> Arc<InMemoryUsers> {
    let mut account = record(OWNER, "owner@example.com");
    account.avatar_key = Some(AvatarKey::parse(AVATAR).unwrap());
    Arc::new(InMemoryUsers::new().with(account))
}

#[tokio::test]
async fn the_avatar_object_is_deleted_with_the_account() {
    let users = user_with_avatar();
    let store = Arc::new(FakeObjectStore::new());
    store
        .put_now(AVATAR, b"image".to_vec(), "image/webp")
        .unwrap();
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)));
    let handler = handler_with_store(
        users,
        remover,
        UserDeletionCleanups::new(),
        now(),
        Arc::clone(&store),
    );

    handler.handle(command(OWNER, Some(owner()))).await.unwrap();

    assert_eq!(store.keys().unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn a_failed_object_delete_is_logged_and_the_deletion_stands() {
    let users = user_with_avatar();
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)));
    let handler = handler_with_store(
        Arc::clone(&users),
        remover,
        UserDeletionCleanups::new(),
        now(),
        Arc::new(FakeObjectStore::failing()),
    );
    let (log, _guard) = LogRecorder::install();

    handler.handle(command(OWNER, Some(owner()))).await.unwrap();

    assert_eq!(log.lines().len(), 1);
    assert!(!stored(&users, OWNER).await);
}

#[tokio::test]
async fn another_users_account_is_forbidden_and_stays() {
    let users = users();
    let (handler, remover) = handler(&users);

    let error = handler
        .handle(command(OTHER, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(error, UserDeletionError::Forbidden));
    assert!(stored(&users, OTHER).await);
    assert_eq!(remover.removed().len(), 0);
}

#[tokio::test]
async fn a_missing_user_is_not_found_for_a_signed_in_caller() {
    let users = users();
    let (handler, _remover) = handler(&users);

    let error = handler
        .handle(command(MISSING, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(error, UserDeletionError::NotFound));
}

#[tokio::test]
async fn an_identifier_that_is_not_a_uuid_is_not_found() {
    let users = users();
    let (handler, _remover) = handler(&users);

    let error = handler
        .handle(command("abc", Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(error, UserDeletionError::NotFound));
}

#[tokio::test]
async fn an_anonymous_caller_and_a_caller_without_the_role_are_forbidden() {
    let users = users();
    let (handler, remover) = handler(&users);
    let without_role = Principal::new(OWNER.to_owned(), None, Vec::new());

    for caller in [None, Some(without_role)] {
        let error = handler.handle(command(OWNER, caller)).await.unwrap_err();

        assert!(matches!(error, UserDeletionError::Forbidden));
    }
    assert!(stored(&users, OWNER).await);
    assert_eq!(remover.removed().len(), 0);
}

#[tokio::test]
async fn an_unavailable_user_store_is_reported() {
    let users = Arc::new(InMemoryUsers::failing());
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)));
    let handler = handler_over(users, remover, UserDeletionCleanups::new(), now());

    let error = handler
        .handle(command(OWNER, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(error, UserDeletionError::Unavailable(_)));
}

#[tokio::test]
async fn an_unavailable_remover_is_a_removal_failure_and_keeps_the_user() {
    let users = users();
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)).unavailable());
    let handler = handler_over(
        Arc::clone(&users),
        remover,
        UserDeletionCleanups::new(),
        now(),
    );

    let error = handler
        .handle(command(OWNER, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(error, UserDeletionError::Removal(_)));
    assert!(stored(&users, OWNER).await);
}

#[tokio::test]
async fn an_account_removed_by_another_request_meanwhile_is_not_found() {
    #[derive(Debug)]
    struct GoneRemover;

    #[async_trait]
    impl user_domain::deletion::AccountRemover for GoneRemover {
        async fn remove(
            &self,
            _removal: &user_domain::deletion::AccountRemoval,
            _cleanups: &[Arc<dyn UserDeletionCleanup>],
        ) -> Result<(), user_domain::deletion::AccountRemovalError> {
            Err(user_domain::deletion::AccountRemovalError::Gone)
        }
    }
    let handler = DeleteUserHandler::new(DeleteUserPorts {
        users: users(),
        remover: Arc::new(GoneRemover),
        step_up: recent(),
        cleanups: UserDeletionCleanups::new(),
        store: Arc::new(FakeObjectStore::new()),
        clock: Arc::new(FakeClock::at(now())),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        events_topic: TOPIC.to_owned(),
        audit: Arc::new(RecordedAudit::default()),
    });

    let error = handler
        .handle(command(OWNER, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(error, UserDeletionError::NotFound));
}

#[derive(Debug)]
struct Noting(&'static str, bool);

#[async_trait]
impl UserDeletionCleanup for Noting {
    async fn cleanup(
        &self,
        transaction: &mut dyn DeletionTransaction,
        user: &User,
    ) -> Result<(), BoxError> {
        let fake = transaction
            .as_any_mut()
            .downcast_mut::<FakeTransaction>()
            .ok_or("not the fake transaction")?;
        fake.notes.push(format!("{} {}", self.0, user.id()));
        if self.1 { Err("boom".into()) } else { Ok(()) }
    }
}

#[tokio::test]
async fn every_registered_cleanup_runs_in_the_transaction_of_the_deletion() {
    let users = users();
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)));
    let cleanups = UserDeletionCleanups::new()
        .with(Arc::new(Noting("first", false)))
        .with(Arc::new(Noting("second", false)));
    let handler = handler_over(Arc::clone(&users), Arc::clone(&remover), cleanups, now());

    handler.handle(command(OWNER, Some(owner()))).await.unwrap();

    assert_eq!(
        remover.removed()[0].notes,
        [format!("first {OWNER}"), format!("second {OWNER}")]
    );
    assert!(!stored(&users, OWNER).await);
}

#[tokio::test]
async fn a_failing_cleanup_fails_the_deletion_and_keeps_the_user() {
    let users = users();
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)));
    let cleanups = UserDeletionCleanups::new().with(Arc::new(Noting("broken", true)));
    let handler = handler_over(Arc::clone(&users), Arc::clone(&remover), cleanups, now());

    let error = handler
        .handle(command(OWNER, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(error, UserDeletionError::Removal(_)));
    assert!(stored(&users, OWNER).await);
    assert_eq!(remover.removed().len(), 0);
}

#[tokio::test]
async fn a_time_before_1970_cannot_be_written_to_the_envelope() {
    let users = users();
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)));
    let before = SystemTime::UNIX_EPOCH - Duration::from_secs(1);
    let handler = handler_over(
        Arc::clone(&users),
        remover,
        UserDeletionCleanups::new(),
        before,
    );

    let error = handler
        .handle(command(OWNER, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(error, UserDeletionError::Event(_)));
    assert!(stored(&users, OWNER).await);
}

#[test]
fn the_errors_say_what_failed() {
    assert_eq!(UserDeletionError::NotFound.to_string(), "user not found");
    assert_eq!(UserDeletionError::Forbidden.to_string(), "access denied");
}

fn two_factor_users() -> Arc<InMemoryUsers> {
    Arc::new(InMemoryUsers::new().with(UserRecord {
        two_factor_enabled: true,
        two_factor_secret: Some(ENCRYPTED.to_owned()),
        ..record(OWNER, "owner@example.com")
    }))
}

fn stepped(
    users: &Arc<InMemoryUsers>,
    step_up: StepUp,
) -> (DeleteUserHandler, Arc<FakeAccountRemover>) {
    let remover = Arc::new(FakeAccountRemover::new(Arc::clone(users)));
    let handler = handler_stepped(
        (Arc::clone(users), Arc::clone(&remover)),
        UserDeletionCleanups::new(),
        now(),
        Arc::new(FakeObjectStore::new()),
        step_up,
    );
    (handler, remover)
}

#[tokio::test]
async fn a_sign_in_older_than_the_window_must_be_repeated_and_nothing_is_removed() {
    let users = users();
    let old = step_up(
        Some(Duration::from_secs(301)),
        MemoryStore::default(),
        false,
    );
    let (handler, remover) = stepped(&users, old);

    let error = handler
        .handle(command(OWNER, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        UserDeletionError::StepUp(StepUpError::ReauthenticationRequired)
    ));
    assert!(stored(&users, OWNER).await);
    assert_eq!(remover.removed().len(), 0);
}

#[tokio::test]
async fn a_token_without_a_session_must_sign_in_again() {
    let users = users();
    let (handler, _remover) = handler(&users);
    let sessionless = Principal::new(OWNER.to_owned(), None, vec![ROLE_USER.to_owned()]);

    let error = handler
        .handle(command(OWNER, Some(sessionless)))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        UserDeletionError::StepUp(StepUpError::ReauthenticationRequired)
    ));
    assert!(stored(&users, OWNER).await);
}

#[tokio::test]
async fn the_record_of_another_user_is_forbidden_before_any_step_up() {
    let users = users();
    let old = step_up(
        Some(Duration::from_secs(301)),
        MemoryStore::default(),
        false,
    );
    let (handler, _remover) = stepped(&users, old);

    let error = handler
        .handle(command(OTHER, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(error, UserDeletionError::Forbidden));
}

#[tokio::test]
async fn an_account_with_two_factor_needs_a_code() {
    let users = two_factor_users();
    let (handler, remover) = stepped(&users, recent());

    let error = handler
        .handle(command(OWNER, Some(owner())))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        UserDeletionError::StepUp(StepUpError::CodeRequired)
    ));
    assert!(stored(&users, OWNER).await);
    assert_eq!(remover.removed().len(), 0);
}

#[tokio::test]
async fn a_wrong_code_keeps_the_account_and_a_valid_code_removes_it() {
    let users = two_factor_users();
    let (handler, remover) = stepped(&users, recent());
    let with_code = |code: &str| DeleteUser {
        two_factor_code: Some(code.to_owned()),
        ..command(OWNER, Some(owner()))
    };

    let error = handler.handle(with_code("000000")).await.unwrap_err();
    assert!(matches!(
        error,
        UserDeletionError::StepUp(StepUpError::CodeInvalid)
    ));
    assert!(stored(&users, OWNER).await);

    handler.handle(with_code(CODE)).await.unwrap();
    assert!(!stored(&users, OWNER).await);
    assert_eq!(remover.removed().len(), 1);
}

#[test]
fn the_debug_form_names_the_user_and_leaves_the_code_out() {
    let text = format!(
        "{:?}",
        DeleteUser {
            two_factor_code: Some("123456".to_owned()),
            ..command(OWNER, None)
        }
    );

    assert!(text.contains(OWNER), "{text}");
    assert!(!text.contains("123456"), "{text}");
}

#[tokio::test]
async fn a_refused_deletion_is_audited() {
    let audit = Arc::new(RecordedAudit::default());
    let users = users();
    let handler = DeleteUserHandler::new(DeleteUserPorts {
        remover: Arc::new(FakeAccountRemover::new(Arc::clone(&users))),
        users,
        step_up: recent(),
        cleanups: UserDeletionCleanups::new(),
        store: Arc::new(FakeObjectStore::new()),
        clock: Arc::new(FakeClock::at(now())),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        events_topic: TOPIC.to_owned(),
        audit: Arc::<RecordedAudit>::clone(&audit),
    });
    let sessionless = Principal::new(OWNER.to_owned(), None, vec![ROLE_USER.to_owned()]);

    let refused = handler.handle(command(OWNER, Some(sessionless))).await;

    assert!(refused.is_err());
    assert_refused(&audit, "reauthentication_required");
}
