use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde_json::Value;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{AuditKind, CommandHandler as _};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::credential::{HashingFailed, PasswordHasher};
use user_domain::profile::{ProfileChange, ProfileError, ProfileEvents, ProfileStore};
use user_domain::session::RevokedCount;
use user_domain::user::{Initials, UserRecord};

use super::{UpdateUser, UpdateUserError, UpdateUserHandler, UpdateUserPorts};
use crate::command::sign_in::doubles::{PlainHasher, RecordedAudit};
use crate::command::two_factor::doubles::{CODE, ENCRYPTED, MemoryStore, SESSION_ID};
use crate::step_up::StepUpError;
use crate::step_up::doubles::{recent, step_up};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";
const MISSING: &str = "8be90127-9840-4235-a6da-39b8debfb222";
const TOPIC: &str = "user.events.v1";
const REVOKED: u64 = 3;

/// What the double store was asked to write.
#[derive(Debug, Clone)]
struct Written {
    record: UserRecord,
    revoked: bool,
    keeps: Option<String>,
    messages: Vec<OutboxMessage>,
}

#[derive(Debug, Default)]
struct FakeStore {
    written: Mutex<Vec<Written>>,
    fails: bool,
}

impl FakeStore {
    fn only(&self) -> Written {
        let written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(written.len(), 1, "one update was stored");
        written[0].clone()
    }

    fn is_empty(&self) -> bool {
        self.written
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }
}

#[async_trait]
impl ProfileStore for FakeStore {
    async fn store(
        &self,
        change: &ProfileChange<'_>,
        events: ProfileEvents<'_>,
    ) -> Result<(), ProfileError> {
        if self.fails {
            return Err(ProfileError::Unavailable);
        }
        let messages = events(RevokedCount {
            sessions: REVOKED,
            refresh_tokens: 5,
        })?;
        self.written
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Written {
                record: change.user.record().clone(),
                revoked: change.revoke_others.is_some(),
                keeps: change
                    .revoke_others
                    .and_then(|others| others.keep_session_id.map(str::to_owned)),
                messages,
            });
        Ok(())
    }
}

/// Accepts every current password and cannot hash a new one.
#[derive(Debug)]
struct VerifiesOnly;

#[async_trait]
impl PasswordHasher for VerifiesOnly {
    async fn hash(&self, _plain_password: &str) -> Result<String, HashingFailed> {
        Err(HashingFailed {
            reason: "double".to_owned(),
        })
    }

    async fn verify(&self, _hash: &str, _plain_password: &str) -> Result<bool, HashingFailed> {
        Ok(true)
    }

    fn needs_rehash(&self, _hash: &str) -> bool {
        false
    }
}

struct Rig {
    handler: UpdateUserHandler,
    store: Arc<FakeStore>,
    audit: Arc<RecordedAudit>,
}

struct Setup {
    users: InMemoryUsers,
    store: FakeStore,
    hasher: Arc<dyn PasswordHasher>,
    step_up: crate::step_up::StepUp,
    now: SystemTime,
}

fn owner_record() -> UserRecord {
    UserRecord {
        password_hash: "plain:Passw0rd1".to_owned(),
        ..record(OWNER, "owner@example.com")
    }
}

fn setup() -> Setup {
    Setup {
        users: InMemoryUsers::new()
            .with(owner_record())
            .with(record(OTHER, "other@example.com")),
        store: FakeStore::default(),
        hasher: Arc::new(PlainHasher { failing: false }),
        step_up: recent(),
        now: SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(1_000))
            .unwrap(),
    }
}

impl Setup {
    fn rig(self) -> Rig {
        let store = Arc::new(self.store);
        let audit = Arc::new(RecordedAudit::default());
        let handler = UpdateUserHandler::new(UpdateUserPorts {
            users: Arc::new(self.users),
            hasher: self.hasher,
            step_up: self.step_up,
            store: Arc::<FakeStore>::clone(&store),
            clock: Arc::new(FakeClock::at(self.now)),
            ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            audit: Arc::<RecordedAudit>::clone(&audit),
            events_topic: TOPIC.to_owned(),
        });
        Rig {
            handler,
            store,
            audit,
        }
    }
}

fn caller(subject: &str) -> Principal {
    Principal::new(
        subject.to_owned(),
        Some(SESSION_ID.to_owned()),
        vec![ROLE_USER.to_owned()],
    )
}

fn command() -> UpdateUser {
    UpdateUser {
        id: OWNER.to_owned(),
        caller: caller(OWNER),
        email: "owner@example.com".to_owned(),
        initials: None,
        new_password: None,
        old_password: None,
        two_factor_code: None,
    }
}

fn types(written: &Written) -> Vec<&str> {
    written
        .messages
        .iter()
        .map(|message| message.event_type.as_str())
        .collect()
}

fn payload(written: &Written, event_type: &str) -> Value {
    let message = written
        .messages
        .iter()
        .find(|message| message.event_type == event_type)
        .unwrap();
    let envelope: Value = serde_json::from_str(&message.payload).unwrap();
    envelope["data"].clone()
}

#[tokio::test]
async fn new_initials_are_stored_with_one_updated_event_and_no_revocation() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            initials: Some(Initials::parse("New Name").unwrap()),
            ..command()
        })
        .await
        .unwrap();

    let written = rig.store.only();
    assert_eq!(written.record.initials, "New Name");
    assert!(!written.revoked);
    assert_eq!(types(&written), ["user.updated"]);
    let data = payload(&written, "user.updated");
    assert_eq!(data["userId"], OWNER);
    assert_eq!(data["fullNameChanged"], true);
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn an_update_without_changes_still_queues_the_updated_event() {
    let rig = setup().rig();

    rig.handler.handle(command()).await.unwrap();

    let written = rig.store.only();
    assert_eq!(written.record.password_hash, "plain:Passw0rd1");
    assert_eq!(written.record.pending_email, None);
    assert_eq!(payload(&written, "user.updated")["fullNameChanged"], false);
}

#[tokio::test]
async fn a_password_change_hashes_the_password_and_revokes_the_other_sessions() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            new_password: Some("NewPassw0rd2".to_owned()),
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        })
        .await
        .unwrap();

    let written = rig.store.only();
    assert_eq!(written.record.password_hash, "plain:NewPassw0rd2");
    assert!(written.revoked);
    assert_eq!(written.keeps.as_deref(), Some(SESSION_ID));
    assert_eq!(
        types(&written),
        [
            "password.changed",
            "user.updated",
            "user.all_sessions_revoked"
        ]
    );
    let revoked = payload(&written, "user.all_sessions_revoked");
    assert_eq!(revoked["reason"], "password_change");
    assert_eq!(revoked["revokedCount"], REVOKED);
    assert_eq!(revoked["userId"], OWNER);
    let audit = rig.audit.events();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].kind, AuditKind::SessionRevoked);
}

#[tokio::test]
async fn a_token_without_a_session_keeps_none() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            caller: Principal::new(OWNER.to_owned(), None, vec![ROLE_USER.to_owned()]),
            new_password: Some("NewPassw0rd2".to_owned()),
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        })
        .await
        .unwrap();

    let only = rig.store.only();
    assert!(only.revoked);
    assert_eq!(only.keeps, None);
}

#[tokio::test]
async fn a_new_password_equal_to_the_old_one_is_no_change() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            new_password: Some("Passw0rd1".to_owned()),
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        })
        .await
        .unwrap();

    let written = rig.store.only();
    assert_eq!(written.record.password_hash, "plain:Passw0rd1");
    assert!(!written.revoked);
    assert_eq!(types(&written), ["user.updated"]);
}

#[tokio::test]
async fn a_wrong_or_missing_current_password_refuses_a_password_change() {
    for old_password in [Some("wrong".to_owned()), None] {
        let rig = setup().rig();

        let result = rig
            .handler
            .handle(UpdateUser {
                new_password: Some("NewPassw0rd2".to_owned()),
                old_password,
                ..command()
            })
            .await;

        assert!(matches!(result, Err(UpdateUserError::InvalidPassword)));
        assert!(rig.store.is_empty());
    }
}

#[tokio::test]
async fn a_current_password_that_is_sent_is_always_verified() {
    let rig = setup().rig();

    let result = rig
        .handler
        .handle(UpdateUser {
            old_password: Some("wrong".to_owned()),
            ..command()
        })
        .await;

    assert!(matches!(result, Err(UpdateUserError::InvalidPassword)));
    let right = setup().rig();
    right
        .handler
        .handle(UpdateUser {
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn an_account_without_a_known_password_cannot_change_it_here() {
    let mut setup = setup();
    setup.users = InMemoryUsers::new().with(UserRecord {
        has_password: Some(false),
        ..owner_record()
    });
    let rig = setup.rig();

    let result = rig
        .handler
        .handle(UpdateUser {
            new_password: Some("NewPassw0rd2".to_owned()),
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        })
        .await;

    assert!(matches!(result, Err(UpdateUserError::InvalidPassword)));
}

#[tokio::test]
async fn a_new_address_becomes_the_pending_one_after_the_step_up() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            email: "new@example.com".to_owned(),
            ..command()
        })
        .await
        .unwrap();

    let written = rig.store.only();
    assert_eq!(written.record.email, "owner@example.com");
    assert_eq!(
        written.record.pending_email.as_deref(),
        Some("new@example.com")
    );
    assert_eq!(types(&written), ["email.change_requested", "user.updated"]);
}

#[tokio::test]
async fn an_address_change_needs_a_recent_sign_in() {
    let mut setup = setup();
    setup.step_up = step_up(
        Some(Duration::from_secs(301)),
        MemoryStore::default(),
        false,
    );
    let rig = setup.rig();

    let result = rig
        .handler
        .handle(UpdateUser {
            email: "new@example.com".to_owned(),
            ..command()
        })
        .await;

    assert!(matches!(
        result,
        Err(UpdateUserError::StepUp(
            StepUpError::ReauthenticationRequired
        ))
    ));
    assert!(rig.store.is_empty());
}

#[tokio::test]
async fn an_address_change_of_an_account_with_two_factor_needs_a_code() {
    let two_factor = || UserRecord {
        two_factor_enabled: true,
        two_factor_secret: Some(ENCRYPTED.to_owned()),
        ..owner_record()
    };
    let change = |code: Option<&str>| UpdateUser {
        email: "new@example.com".to_owned(),
        two_factor_code: code.map(str::to_owned),
        ..command()
    };
    let mut without = setup();
    without.users = InMemoryUsers::new().with(two_factor());
    let rig = without.rig();
    let result = rig.handler.handle(change(None)).await;
    assert!(matches!(
        result,
        Err(UpdateUserError::StepUp(StepUpError::CodeRequired))
    ));
    assert!(rig.store.is_empty());

    let mut with_code = setup();
    with_code.users = InMemoryUsers::new().with(two_factor());
    let rig = with_code.rig();
    rig.handler.handle(change(Some(CODE))).await.unwrap();
    assert_eq!(
        rig.store.only().record.pending_email.as_deref(),
        Some("new@example.com")
    );
}

#[tokio::test]
async fn the_own_address_in_another_case_needs_no_step_up_and_withdraws_a_pending_change() {
    let mut setup = setup();
    setup.step_up = step_up(None, MemoryStore::default(), false);
    setup.users = InMemoryUsers::new().with(UserRecord {
        pending_email: Some("pending@example.com".to_owned()),
        ..owner_record()
    });
    let rig = setup.rig();

    rig.handler
        .handle(UpdateUser {
            email: "Owner@Example.com".to_owned(),
            ..command()
        })
        .await
        .unwrap();

    let written = rig.store.only();
    assert_eq!(written.record.email, "owner@example.com");
    assert_eq!(written.record.pending_email, None);
    assert_eq!(types(&written), ["user.updated"]);
}

#[tokio::test]
async fn a_missing_user_a_foreign_record_and_a_token_without_the_role_are_refused() {
    let rig = setup().rig();
    let missing = rig
        .handler
        .handle(UpdateUser {
            id: MISSING.to_owned(),
            ..command()
        })
        .await;
    assert!(matches!(missing, Err(UpdateUserError::NotFound)));

    let foreign = rig
        .handler
        .handle(UpdateUser {
            id: OTHER.to_owned(),
            ..command()
        })
        .await;
    assert!(matches!(foreign, Err(UpdateUserError::Forbidden)));

    let no_role = rig
        .handler
        .handle(UpdateUser {
            caller: Principal::new(OWNER.to_owned(), None, Vec::new()),
            ..command()
        })
        .await;
    assert!(matches!(no_role, Err(UpdateUserError::Forbidden)));
    assert!(rig.store.is_empty());
}

#[tokio::test]
async fn failing_dependencies_are_failures() {
    let mut users = setup();
    users.users = InMemoryUsers::failing();
    assert!(matches!(
        users.rig().handler.handle(command()).await,
        Err(UpdateUserError::Users(_))
    ));

    let mut hasher = setup();
    hasher.hasher = Arc::new(PlainHasher { failing: true });
    let verify = hasher
        .rig()
        .handler
        .handle(UpdateUser {
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        })
        .await;
    assert!(matches!(verify, Err(UpdateUserError::Hashing(_))));

    let mut hash = setup();
    hash.hasher = Arc::new(VerifiesOnly);
    let hashed_new = UpdateUser {
        new_password: Some("NewPassw0rd2".to_owned()),
        old_password: Some("Passw0rd1".to_owned()),
        ..command()
    };
    assert!(matches!(
        hash.rig().handler.handle(hashed_new).await,
        Err(UpdateUserError::Hashing(_))
    ));

    let mut store = setup();
    store.store.fails = true;
    assert!(matches!(
        store.rig().handler.handle(command()).await,
        Err(UpdateUserError::Store(ProfileError::Unavailable))
    ));
}

#[tokio::test]
async fn an_event_that_cannot_be_written_is_a_store_failure() {
    let mut setup = setup();
    setup.now = SystemTime::UNIX_EPOCH
        .checked_sub(Duration::from_secs(3_600))
        .unwrap();
    let rig = setup.rig();

    let result = rig.handler.handle(command()).await;

    assert!(matches!(
        result,
        Err(UpdateUserError::Store(ProfileError::Events(_)))
    ));
}

#[test]
fn only_a_new_password_that_differs_from_the_old_one_is_a_change() {
    let change = |new: Option<&str>, old: Option<&str>| UpdateUser {
        new_password: new.map(str::to_owned),
        old_password: old.map(str::to_owned),
        ..command()
    };

    assert!(change(Some("a"), None).changes_password());
    assert!(change(Some("a"), Some("b")).changes_password());
    assert!(!change(Some("a"), Some("a")).changes_password());
    assert!(!change(None, Some("a")).changes_password());
    assert!(!change(None, None).changes_password());
}

#[test]
fn the_debug_form_names_the_user_and_nothing_secret() {
    let text = format!(
        "{:?}",
        UpdateUser {
            new_password: Some("NewPassw0rd2".to_owned()),
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        }
    );

    assert!(text.contains(OWNER));
    assert!(!text.contains("Passw0rd"));
}

#[test]
fn the_invalid_password_error_has_its_php_text_and_code() {
    assert_eq!(
        UpdateUserError::InvalidPassword.to_string(),
        "Old password is invalid"
    );
    assert_eq!(UpdateUserError::INVALID_PASSWORD_CODE, "INVALID_PASSWORD");
    assert_eq!(
        UpdateUserError::INVALID_PASSWORD_TEMPLATE,
        "error.invalid-password"
    );
}
