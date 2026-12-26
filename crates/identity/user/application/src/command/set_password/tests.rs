use crate::audit::doubles::assert_refused;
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
use user_domain::email_change::EmailChangeWrite;
use user_domain::profile::{ProfileChange, ProfileError, ProfileEvents, ProfileStore};
use user_domain::session::RevokedCount;
use user_domain::user::UserRecord;

use super::{SetPassword, SetPasswordError, SetPasswordHandler, SetPasswordPorts};
use crate::command::sign_in::doubles::{PlainHasher, RecordedAudit};
use crate::command::two_factor::doubles::{CLIENT, CODE, ENCRYPTED, MemoryStore, SESSION_ID};
use crate::step_up::StepUpError;
use crate::step_up::doubles::{recent, step_up};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb230";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb231";
const MISSING: &str = "8be90127-9840-4235-a6da-39b8debfb232";
const TOPIC: &str = "user.events.v1";
const REVOKED: u64 = 2;

#[derive(Debug, Clone)]
struct Written {
    record: UserRecord,
    keeps: Option<String>,
    revokes: bool,
    withdraws_request: bool,
    messages: Vec<OutboxMessage>,
}

#[derive(Debug, Default)]
struct FakeStore {
    written: Mutex<Vec<Written>>,
    fails: bool,
}

impl FakeStore {
    fn all(&self) -> Vec<Written> {
        self.written
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn only(&self) -> Written {
        let all = self.all();
        assert_eq!(all.len(), 1, "one change was stored");
        all[0].clone()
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
            refresh_tokens: 1,
        })?;
        self.written
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Written {
                record: change.user.record().clone(),
                keeps: change
                    .revoke_others
                    .and_then(|others| others.keep_session_id.map(str::to_owned)),
                revokes: change.revoke_others.is_some(),
                withdraws_request: matches!(change.email_change, EmailChangeWrite::Withdraw),
                messages,
            });
        Ok(())
    }
}

struct Rig {
    handler: SetPasswordHandler,
    store: Arc<FakeStore>,
    audit: Arc<RecordedAudit>,
}

struct Setup {
    users: InMemoryUsers,
    store: FakeStore,
    hasher: PlainHasher,
    step_up: crate::step_up::StepUp,
}

fn social_record() -> UserRecord {
    UserRecord {
        has_password: Some(false),
        ..record(OWNER, "owner@example.com")
    }
}

fn setup() -> Setup {
    Setup {
        users: InMemoryUsers::new()
            .with(UserRecord {
                pending_email: Some("pending@example.com".to_owned()),
                ..social_record()
            })
            .with(record(OTHER, "other@example.com")),
        store: FakeStore::default(),
        hasher: PlainHasher { failing: false },
        step_up: recent(),
    }
}

impl Setup {
    fn rig(self) -> Rig {
        let store = Arc::new(self.store);
        let audit = Arc::new(RecordedAudit::default());
        let handler = SetPasswordHandler::new(SetPasswordPorts {
            users: Arc::new(self.users),
            hasher: Arc::new(self.hasher),
            step_up: self.step_up,
            store: Arc::<FakeStore>::clone(&store),
            clock: Arc::new(FakeClock::at(
                SystemTime::UNIX_EPOCH
                    .checked_add(Duration::from_secs(1_000))
                    .unwrap(),
            )),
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

fn command() -> SetPassword {
    SetPassword {
        id: OWNER.to_owned(),
        caller: Principal::new(
            OWNER.to_owned(),
            Some(SESSION_ID.to_owned()),
            vec![ROLE_USER.to_owned()],
        ),
        new_password: "NewPassw0rd2".to_owned(),
        two_factor_code: None,
        client_address: CLIENT.to_owned(),
    }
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
async fn the_first_password_is_hashed_stored_and_the_other_sessions_are_revoked() {
    let rig = setup().rig();

    rig.handler.handle(command()).await.unwrap();

    let written = rig.store.only();
    assert_eq!(written.record.password_hash, "plain:NewPassw0rd2");
    assert_eq!(written.record.has_password, Some(true));
    assert!(written.revokes);
    assert!(written.withdraws_request);
    assert_eq!(written.record.pending_email, None);
    assert_eq!(written.keeps.as_deref(), Some(SESSION_ID));
    let types: Vec<&str> = written
        .messages
        .iter()
        .map(|message| message.event_type.as_str())
        .collect();
    assert_eq!(
        types,
        [
            "password.changed",
            "user.updated",
            "user.all_sessions_revoked"
        ]
    );
    assert_eq!(payload(&written, "user.updated")["fullNameChanged"], false);
    let revoked = payload(&written, "user.all_sessions_revoked");
    assert_eq!(revoked["reason"], "password_change");
    assert_eq!(revoked["revokedCount"], REVOKED);
    assert_eq!(revoked["userId"], OWNER);
    let audit = rig.audit.events();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].kind, AuditKind::SessionRevoked);
    assert_eq!(audit[0].client_ip, Some(CLIENT.parse().unwrap()));
}

#[tokio::test]
async fn a_token_without_a_session_has_no_recent_sign_in() {
    let rig = setup().rig();

    let result = rig
        .handler
        .handle(SetPassword {
            caller: Principal::new(OWNER.to_owned(), None, vec![ROLE_USER.to_owned()]),
            ..command()
        })
        .await;

    assert!(matches!(
        result,
        Err(SetPasswordError::StepUp(
            StepUpError::ReauthenticationRequired
        ))
    ));
    assert_eq!(rig.store.all().len(), 0);
}

#[tokio::test]
async fn an_account_with_a_password_answers_already_set_before_any_step_up() {
    let mut with_password = setup();
    with_password.users = InMemoryUsers::new().with(record(OWNER, "owner@example.com"));
    with_password.step_up = step_up(None, MemoryStore::default(), false);
    let rig = with_password.rig();

    let result = rig.handler.handle(command()).await;

    assert!(matches!(result, Err(SetPasswordError::AlreadySet(_))));
    assert_eq!(rig.store.all().len(), 0);
}

#[tokio::test]
async fn an_account_whose_state_is_unknown_counts_as_having_a_password() {
    let mut unknown = setup();
    unknown.users = InMemoryUsers::new().with(UserRecord {
        has_password: None,
        ..record(OWNER, "owner@example.com")
    });
    let rig = unknown.rig();

    let result = rig.handler.handle(command()).await;

    assert!(matches!(result, Err(SetPasswordError::AlreadySet(_))));
}

#[tokio::test]
async fn a_second_call_after_the_first_is_refused() {
    let first = setup().rig();
    first.handler.handle(command()).await.unwrap();
    let mut second = setup();
    second.users = InMemoryUsers::new().with(first.store.only().record);
    let rig = second.rig();

    let result = rig.handler.handle(command()).await;

    assert!(matches!(result, Err(SetPasswordError::AlreadySet(_))));
    assert_eq!(rig.store.all().len(), 0);
}

#[tokio::test]
async fn a_stale_or_missing_sign_in_is_refused() {
    for age in [Some(Duration::from_secs(301)), None] {
        let mut stale = setup();
        stale.step_up = step_up(age, MemoryStore::default(), false);
        let rig = stale.rig();

        let result = rig.handler.handle(command()).await;

        assert!(matches!(
            result,
            Err(SetPasswordError::StepUp(
                StepUpError::ReauthenticationRequired
            ))
        ));
        assert_eq!(rig.store.all().len(), 0);
        assert_refused(&rig.audit, "reauthentication_required");
    }
}

#[tokio::test]
async fn two_factor_needs_a_valid_code() {
    let two_factor = || {
        InMemoryUsers::new().with(UserRecord {
            two_factor_enabled: true,
            two_factor_secret: Some(ENCRYPTED.to_owned()),
            ..social_record()
        })
    };
    let mut without = setup();
    without.users = two_factor();
    let rig = without.rig();
    let missing = rig.handler.handle(command()).await;
    assert!(matches!(
        missing,
        Err(SetPasswordError::StepUp(StepUpError::CodeRequired))
    ));

    let mut wrong = setup();
    wrong.users = two_factor();
    let rig = wrong.rig();
    let result = rig
        .handler
        .handle(SetPassword {
            two_factor_code: Some("000000".to_owned()),
            ..command()
        })
        .await;
    assert!(matches!(
        result,
        Err(SetPasswordError::StepUp(StepUpError::CodeInvalid))
    ));
    assert_eq!(rig.store.all().len(), 0);

    let mut right = setup();
    right.users = two_factor();
    let rig = right.rig();
    rig.handler
        .handle(SetPassword {
            two_factor_code: Some(CODE.to_owned()),
            ..command()
        })
        .await
        .unwrap();
    assert_eq!(rig.store.only().record.has_password, Some(true));
}

/// The code is not looked at before the hash, so a hasher that cannot answer leaves it unspent.
#[tokio::test]
async fn a_failing_hasher_is_answered_before_the_second_factor_is_looked_at() {
    let mut parts = setup();
    parts.users = InMemoryUsers::new().with(UserRecord {
        two_factor_enabled: true,
        two_factor_secret: Some(ENCRYPTED.to_owned()),
        ..social_record()
    });
    parts.hasher = PlainHasher { failing: true };
    let rig = parts.rig();

    let result = rig
        .handler
        .handle(SetPassword {
            two_factor_code: Some("000000".to_owned()),
            ..command()
        })
        .await;

    assert!(matches!(result, Err(SetPasswordError::Hashing(_))));
    assert_eq!(rig.store.all().len(), 0);
}

#[tokio::test]
async fn a_missing_user_a_foreign_record_and_a_token_without_the_role_are_refused() {
    let rig = setup().rig();
    let missing = rig
        .handler
        .handle(SetPassword {
            id: MISSING.to_owned(),
            ..command()
        })
        .await;
    assert!(matches!(missing, Err(SetPasswordError::NotFound)));

    let foreign = rig
        .handler
        .handle(SetPassword {
            id: OTHER.to_owned(),
            ..command()
        })
        .await;
    assert!(matches!(foreign, Err(SetPasswordError::Forbidden)));

    let no_role = rig
        .handler
        .handle(SetPassword {
            caller: Principal::new(OWNER.to_owned(), None, Vec::new()),
            ..command()
        })
        .await;
    assert!(matches!(no_role, Err(SetPasswordError::Forbidden)));
    assert_eq!(rig.store.all().len(), 0);
}

#[tokio::test]
async fn failing_dependencies_are_failures() {
    let mut users = setup();
    users.users = InMemoryUsers::failing();
    assert!(matches!(
        users.rig().handler.handle(command()).await,
        Err(SetPasswordError::Users(_))
    ));

    let mut hasher = setup();
    hasher.hasher = PlainHasher { failing: true };
    assert!(matches!(
        hasher.rig().handler.handle(command()).await,
        Err(SetPasswordError::Hashing(_))
    ));

    let mut store = setup();
    store.store.fails = true;
    let rig = store.rig();
    assert!(matches!(
        rig.handler.handle(command()).await,
        Err(SetPasswordError::Store(ProfileError::Unavailable))
    ));
    assert_eq!(rig.audit.events().len(), 0);

    let mut session = setup();
    session.step_up = step_up(Some(Duration::from_secs(1)), MemoryStore::default(), true);
    assert!(matches!(
        session.rig().handler.handle(command()).await,
        Err(SetPasswordError::StepUp(StepUpError::Failed(_)))
    ));
}

#[test]
fn the_debug_output_names_the_user_and_hides_the_password() {
    let printed = format!("{:?}", command());

    assert!(printed.contains(OWNER));
    assert!(!printed.contains("NewPassw0rd2"));
}

#[test]
fn a_change_of_the_account_that_overtook_the_update_asks_for_a_new_sign_in() {
    assert!(matches!(
        super::not_stored(ProfileError::CredentialsChanged),
        SetPasswordError::StepUp(StepUpError::ReauthenticationRequired)
    ));
}
