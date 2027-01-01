use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde_json::Value;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{AuditKind, CommandHandler as _, Counter, Locale};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::confirmation::{MailLimitScope, SignupMailLimitReached};
use user_domain::credential::{HashingFailed, PasswordHasher, TokenGenerator, TokenHash};
use user_domain::email_change::{EmailChangeIssue, EmailChangeWrite};
use user_domain::profile::{
    EmailChangeLimiter, EmailChangeRefusal, ProfileChange, ProfileError, ProfileEvents,
    ProfileStore,
};
use user_domain::session::RevokedCount;
use user_domain::user::{Initials, UserRecord};

use super::{UpdateUser, UpdateUserError, UpdateUserHandler, UpdateUserPorts};
use crate::command::sign_in::doubles::{
    CountedMetrics, CountingLockout, PlainHasher, RecordedAudit,
};
use crate::command::two_factor::doubles::{CODE, ENCRYPTED, MemoryStore, SESSION_ID};
use crate::step_up::StepUpError;
use crate::step_up::doubles::{recent, step_up};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";
const MISSING: &str = "8be90127-9840-4235-a6da-39b8debfb222";
const CLIENT: &str = "203.0.113.7";
const TOPIC: &str = "user.events.v1";
const REVOKED: u64 = 3;

/// What the double store was asked to write.
#[derive(Debug, Clone)]
struct Written {
    record: UserRecord,
    revoked: bool,
    keeps: Option<String>,
    messages: Vec<OutboxMessage>,
    email_change: EmailChange,
}

/// What the update did to the request of the account.
#[derive(Debug, Clone)]
enum EmailChange {
    Withdrawn,
    Replaced(Box<EmailChangeIssue>),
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
                email_change: match change.email_change {
                    EmailChangeWrite::Keep | EmailChangeWrite::Withdraw => EmailChange::Withdrawn,
                    EmailChangeWrite::Replace(issue) => {
                        EmailChange::Replaced(Box::new(issue.clone()))
                    }
                },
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

/// Hands out `confirm-token` and then `cancel-token`, and digests to `digest:<token>`.
#[derive(Debug, Default)]
struct Tokens(AtomicUsize);

impl TokenGenerator for Tokens {
    fn generate(&self, byte_length: usize) -> String {
        assert_eq!(byte_length, 32);
        match self.0.fetch_add(1, Ordering::SeqCst) {
            0 => "confirm-token".to_owned(),
            _ => "cancel-token".to_owned(),
        }
    }

    fn generate_url_safe(&self, byte_length: usize) -> String {
        self.generate(byte_length)
    }
}

impl TokenHash for Tokens {
    fn digest(&self, token: &str) -> String {
        format!("digest:{token}")
    }

    fn matches(&self, candidate: &str, stored_hash: &str) -> bool {
        self.digest(candidate) == stored_hash
    }
}

/// Answers every address change with `refusal`, and keeps who asked.
#[derive(Debug, Default)]
struct FakeLimiter {
    refusal: Option<EmailChangeRefusal>,
    asked: Mutex<Vec<(String, String)>>,
}

#[async_trait]
impl EmailChangeLimiter for FakeLimiter {
    async fn admit(&self, user_id: &str, client_address: &str) -> Result<(), EmailChangeRefusal> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((user_id.to_owned(), client_address.to_owned()));
        self.refusal.map_or(Ok(()), Err)
    }
}

struct Rig {
    limiter: Arc<FakeLimiter>,
    handler: UpdateUserHandler,
    store: Arc<FakeStore>,
    audit: Arc<RecordedAudit>,
    lockout: Arc<CountingLockout>,
    metrics: Arc<CountedMetrics>,
}

struct Setup {
    users: InMemoryUsers,
    store: FakeStore,
    hasher: Arc<dyn PasswordHasher>,
    step_up: crate::step_up::StepUp,
    lockout: CountingLockout,
    limiter: FakeLimiter,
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
        lockout: CountingLockout::new(3),
        limiter: FakeLimiter::default(),
        now: SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(1_000))
            .unwrap(),
    }
}

impl Setup {
    fn rig(self) -> Rig {
        let store = Arc::new(self.store);
        let audit = Arc::new(RecordedAudit::default());
        let lockout = Arc::new(self.lockout);
        let limiter = Arc::new(self.limiter);
        let metrics = Arc::new(CountedMetrics::default());
        let handler = UpdateUserHandler::new(UpdateUserPorts {
            users: Arc::new(self.users),
            hasher: self.hasher,
            step_up: self.step_up,
            email_changes: Arc::<FakeLimiter>::clone(&limiter),
            store: Arc::<FakeStore>::clone(&store),
            clock: Arc::new(FakeClock::at(self.now)),
            ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            audit: Arc::<RecordedAudit>::clone(&audit),
            lockout: Arc::<CountingLockout>::clone(&lockout),
            metrics: Arc::<CountedMetrics>::clone(&metrics),
            events_topic: TOPIC.to_owned(),
            tokens: Arc::new(Tokens::default()),
            token_hash: Arc::new(Tokens::default()),
            frontend_base_url: "https://app.example.com".to_owned(),
        });
        Rig {
            limiter,
            handler,
            store,
            audit,
            lockout,
            metrics,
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
        locale: Locale::En,
        email: "owner@example.com".to_owned(),
        initials: None,
        new_password: None,
        old_password: None,
        two_factor_code: None,
        client_address: CLIENT.to_owned(),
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
async fn a_token_without_a_session_cannot_change_the_password() {
    let rig = setup().rig();

    let result = rig
        .handler
        .handle(UpdateUser {
            caller: Principal::new(OWNER.to_owned(), None, vec![ROLE_USER.to_owned()]),
            new_password: Some("NewPassw0rd2".to_owned()),
            old_password: Some("Passw0rd1".to_owned()),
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
    assert_eq!(rig.lockout.count(), 0);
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
            old_password: Some("Passw0rd1".to_owned()),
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
async fn an_address_change_without_two_factor_needs_the_current_password() {
    for old_password in [None, Some("Wrong0ne".to_owned())] {
        let rig = setup().rig();

        let result = rig
            .handler
            .handle(UpdateUser {
                email: "new@example.com".to_owned(),
                old_password,
                ..command()
            })
            .await;

        assert!(matches!(result, Err(UpdateUserError::InvalidPassword)));
        assert!(rig.store.is_empty());
    }
}

#[tokio::test]
async fn a_stale_sign_in_is_refused_before_the_password_is_asked() {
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
async fn a_refused_password_spends_no_second_factor_code() {
    let mut setup = setup();
    setup.users = InMemoryUsers::new().with(UserRecord {
        two_factor_enabled: true,
        two_factor_secret: Some(ENCRYPTED.to_owned()),
        ..owner_record()
    });
    let rig = setup.rig();

    let result = rig
        .handler
        .handle(UpdateUser {
            email: "new@example.com".to_owned(),
            old_password: Some("Wrong0ne".to_owned()),
            two_factor_code: Some(CODE.to_owned()),
            ..command()
        })
        .await;

    assert!(matches!(result, Err(UpdateUserError::InvalidPassword)));
    assert!(rig.store.is_empty());
}

#[tokio::test]
async fn an_account_without_a_password_changes_its_address_on_the_step_up_alone() {
    let mut setup = setup();
    setup.users = InMemoryUsers::new().with(UserRecord {
        has_password: Some(false),
        ..owner_record()
    });
    let rig = setup.rig();

    rig.handler
        .handle(UpdateUser {
            email: "new@example.com".to_owned(),
            ..command()
        })
        .await
        .unwrap();

    assert_eq!(
        rig.store.only().record.pending_email.as_deref(),
        Some("new@example.com")
    );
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
            old_password: Some("Passw0rd1".to_owned()),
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
    // Active, and too old to count as a recent sign-in.
    let age = Duration::from_secs(600);
    setup.step_up = step_up(Some(age), MemoryStore::default(), false);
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

#[tokio::test]
async fn a_new_address_issues_the_request_with_its_two_tokens_and_mails() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            email: "new@example.com".to_owned(),
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        })
        .await
        .unwrap();

    let written = rig.store.only();
    let EmailChange::Replaced(issue) = written.email_change else {
        panic!("the request was not replaced");
    };
    let request = &issue.request;
    assert_eq!(request.confirmation_token_hash, "digest:confirm-token");
    assert_eq!(request.cancellation_token_hash, "digest:cancel-token");
    assert_eq!(request.old_email, "owner@example.com");
    assert_eq!(request.new_email, "new@example.com");
    assert_eq!(request.user_id.to_string(), OWNER);
    assert_eq!(request.created_at, at(1_000));
    assert_eq!(request.expires_at, at(1_000 + 86_400));
    assert_eq!(issue.mails.len(), 2);
    assert_eq!(issue.mails[0].recipient, "new@example.com");
    assert_eq!(
        issue.mails[0].variables["confirmUrl"],
        "https://app.example.com/email-change/confirm?token=confirm-token&lang=en"
    );
    assert_eq!(issue.mails[1].recipient, "owner@example.com");
    assert_eq!(
        issue.mails[1].variables["cancelUrl"],
        "https://app.example.com/email-change/cancel?token=cancel-token&lang=en"
    );
    assert_eq!(written.record.email, "owner@example.com");
    assert_eq!(
        written.record.pending_email.as_deref(),
        Some("new@example.com")
    );
}

#[tokio::test]
async fn both_mails_of_a_new_address_are_in_the_language_of_the_request() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            locale: Locale::Uk,
            email: "new@example.com".to_owned(),
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        })
        .await
        .unwrap();

    let EmailChange::Replaced(issue) = rig.store.only().email_change else {
        panic!("the request was not replaced");
    };
    let languages: Vec<Locale> = issue.mails.iter().map(|mail| mail.locale).collect();
    assert_eq!(languages, [Locale::Uk, Locale::Uk]);
    assert!(issue.mails[0].variables["confirmUrl"].ends_with("&lang=uk"));
    assert!(issue.mails[1].variables["cancelUrl"].ends_with("&lang=uk"));
}

#[tokio::test]
async fn the_mails_share_the_id_of_the_event_that_requested_the_change() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            email: "new@example.com".to_owned(),
            old_password: Some("Passw0rd1".to_owned()),
            ..command()
        })
        .await
        .unwrap();

    let written = rig.store.only();
    let EmailChange::Replaced(issue) = written.email_change else {
        panic!("the request was not replaced");
    };
    let requested = written
        .messages
        .iter()
        .find(|message| message.event_type == "email.change_requested")
        .unwrap();
    assert_eq!(issue.mails[0].key.event_id, requested.id);
    assert_eq!(issue.mails[1].key.event_id, requested.id);
}

#[tokio::test]
async fn the_current_address_withdraws_the_request() {
    let rig = setup().rig();

    rig.handler.handle(command()).await.unwrap();

    assert!(matches!(
        rig.store.only().email_change,
        EmailChange::Withdrawn
    ));
}

#[tokio::test]
async fn the_current_address_in_another_case_withdraws_the_request_too() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            email: "Owner@Example.com".to_owned(),
            ..command()
        })
        .await
        .unwrap();

    assert!(matches!(
        rig.store.only().email_change,
        EmailChange::Withdrawn
    ));
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

fn wrong(password: &str) -> UpdateUser {
    UpdateUser {
        old_password: Some(password.to_owned()),
        ..command()
    }
}

#[tokio::test]
async fn a_wrong_current_password_counts_and_the_failure_that_reaches_the_limit_locks() {
    let rig = setup().rig();

    for _ in 0..2 {
        let result = rig.handler.handle(wrong("wrong")).await;
        assert!(matches!(result, Err(UpdateUserError::InvalidPassword)));
    }
    assert_eq!(rig.lockout.count(), 2);
    let kinds: Vec<_> = rig.audit.events().iter().map(|event| event.kind).collect();
    assert_eq!(kinds, [AuditKind::AccountChangeRefused; 2]);

    let result = rig.handler.handle(wrong("wrong")).await;

    assert!(matches!(
        result,
        Err(UpdateUserError::Locked { retry_after }) if retry_after == Duration::from_mins(15)
    ));
    assert_eq!(rig.lockout.count(), 3);
    assert_eq!(rig.metrics.count(Counter::AccountLockouts), 1);
    let events = rig.audit.events().split_off(2);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, AuditKind::Lockout);
    assert_eq!(
        events[0].client_ip,
        Some(CLIENT.parse::<std::net::IpAddr>().unwrap())
    );
    assert!(rig.store.is_empty());
    assert!(rig.lockout.clients().iter().all(|client| client == CLIENT));
}

#[tokio::test]
async fn a_locked_account_is_refused_before_the_password_is_looked_at() {
    let mut setup = setup();
    setup.lockout = CountingLockout::new(1);
    let rig = setup.rig();
    rig.handler.handle(wrong("wrong")).await.unwrap_err();

    let result = rig.handler.handle(wrong("Passw0rd1")).await;

    assert!(matches!(result, Err(UpdateUserError::Locked { .. })));
    assert_eq!(rig.lockout.count(), 1);
    assert!(rig.store.is_empty());
    assert_eq!(rig.metrics.count(Counter::AccountLockouts), 1);
    let kinds: Vec<_> = rig.audit.events().iter().map(|event| event.kind).collect();
    assert_eq!(kinds, [AuditKind::Lockout, AuditKind::Lockout]);
}

#[tokio::test]
async fn a_lock_set_while_the_password_is_verified_refuses_a_correct_password() {
    let mut setup = setup();
    setup.lockout.locked_from_read = Some(2);
    let rig = setup.rig();

    let result = rig.handler.handle(wrong("Passw0rd1")).await;

    assert!(matches!(result, Err(UpdateUserError::Locked { .. })));
    assert!(rig.store.is_empty());
    assert_eq!(rig.lockout.count(), 0);
}

#[tokio::test]
async fn a_correct_current_password_forgets_the_failures() {
    let rig = setup().rig();
    rig.handler.handle(wrong("wrong")).await.unwrap_err();
    assert_eq!(rig.lockout.count(), 1);

    rig.handler.handle(wrong("Passw0rd1")).await.unwrap();

    assert_eq!(rig.lockout.count(), 0);
}

#[tokio::test]
async fn a_missing_current_password_is_no_guess_and_an_update_without_one_ignores_the_lock() {
    let rig = setup().rig();

    let result = rig
        .handler
        .handle(UpdateUser {
            new_password: Some("NewPassw0rd2".to_owned()),
            ..command()
        })
        .await;

    assert!(matches!(result, Err(UpdateUserError::InvalidPassword)));
    assert_eq!(rig.lockout.count(), 0);

    let mut locked = setup();
    locked.lockout = CountingLockout::new(0);
    let rig = locked.rig();
    rig.handler.handle(command()).await.unwrap();
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn an_unreachable_lockout_store_refuses_the_password_check() {
    for sensitive in [wrong("Passw0rd1"), wrong("wrong")] {
        let mut setup = setup();
        setup.lockout.failing = true;
        let rig = setup.rig();

        let result = rig.handler.handle(sensitive).await;

        assert!(matches!(
            result,
            Err(UpdateUserError::Unavailable { retry_after }) if retry_after == Duration::from_secs(5)
        ));
        assert!(rig.store.is_empty());
    }
}

#[tokio::test]
async fn a_lockout_store_that_fails_after_the_check_refuses_too() {
    let mut setup = setup();
    setup.lockout.fail_from_read = Some(2);
    let rig = setup.rig();

    let result = rig.handler.handle(wrong("Passw0rd1")).await;

    assert!(matches!(result, Err(UpdateUserError::Unavailable { .. })));
}

#[tokio::test]
async fn a_password_change_needs_a_recent_sign_in_and_the_second_factor() {
    let change = |code: Option<&str>| UpdateUser {
        new_password: Some("NewPassw0rd2".to_owned()),
        old_password: Some("Passw0rd1".to_owned()),
        two_factor_code: code.map(str::to_owned),
        ..command()
    };
    let mut stale = setup();
    stale.step_up = step_up(
        Some(Duration::from_secs(301)),
        MemoryStore::default(),
        false,
    );
    let rig = stale.rig();
    let result = rig.handler.handle(change(None)).await;
    assert!(matches!(
        result,
        Err(UpdateUserError::StepUp(
            StepUpError::ReauthenticationRequired
        ))
    ));
    assert!(rig.store.is_empty());
    assert_eq!(rig.lockout.count(), 0);

    let two_factor = || UserRecord {
        two_factor_enabled: true,
        two_factor_secret: Some(ENCRYPTED.to_owned()),
        ..owner_record()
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
    assert!(rig.store.only().revoked);
}

#[test]
fn a_change_of_the_account_that_overtook_the_update_asks_for_a_new_sign_in() {
    assert!(matches!(
        super::not_stored(ProfileError::CredentialsChanged),
        UpdateUserError::StepUp(StepUpError::ReauthenticationRequired)
    ));
}

#[test]
fn an_address_change_over_a_mail_limit_keeps_the_refusal() {
    let reached = SignupMailLimitReached {
        scope: MailLimitScope::Recipient,
        retry_after: Duration::from_mins(1),
    };

    let error = super::not_stored(ProfileError::MailLimit(reached));

    assert!(matches!(error, UpdateUserError::MailLimit(kept) if kept == reached));
    assert_eq!(error.refusal(), None);
}

/// An address change of the owner, with the password that it owes.
fn address_change() -> UpdateUser {
    UpdateUser {
        email: "new@example.com".to_owned(),
        old_password: Some("Passw0rd1".to_owned()),
        ..command()
    }
}

#[tokio::test]
async fn an_address_change_is_counted_for_the_account_and_the_client() {
    let rig = setup().rig();

    rig.handler.handle(command()).await.unwrap();
    assert!(rig.limiter.asked.lock().unwrap().is_empty());

    rig.handler.handle(address_change()).await.unwrap();
    assert_eq!(
        *rig.limiter.asked.lock().unwrap(),
        [(OWNER.to_owned(), CLIENT.to_owned())]
    );
}

#[tokio::test]
async fn an_address_change_without_the_right_password_uses_nothing_up() {
    let rig = setup().rig();

    rig.handler
        .handle(UpdateUser {
            old_password: Some("wrong".to_owned()),
            ..address_change()
        })
        .await
        .unwrap_err();

    assert!(rig.limiter.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_address_change_over_the_limit_stores_nothing() {
    let reached = SignupMailLimitReached {
        scope: MailLimitScope::Account,
        retry_after: Duration::from_hours(8),
    };
    let mut setup = setup();
    setup.limiter.refusal = Some(reached.into());
    let rig = setup.rig();

    let error = rig.handler.handle(address_change()).await.unwrap_err();

    assert!(matches!(error, UpdateUserError::MailLimit(kept) if kept == reached));
    assert!(rig.store.is_empty());
}

#[tokio::test]
async fn an_address_change_that_cannot_be_counted_is_not_let_through() {
    let retry_after = Duration::from_secs(7);
    let mut setup = setup();
    setup.limiter.refusal = Some(EmailChangeRefusal::Unavailable { retry_after });
    let rig = setup.rig();

    let error = rig.handler.handle(address_change()).await.unwrap_err();

    assert!(
        matches!(error, UpdateUserError::Unavailable { retry_after: kept } if kept == retry_after)
    );
    assert!(rig.store.is_empty());
}

/// An owner whose second factor is on.
fn two_factor_setup() -> Setup {
    Setup {
        users: InMemoryUsers::new().with(UserRecord {
            two_factor_enabled: true,
            two_factor_secret: Some(ENCRYPTED.to_owned()),
            ..owner_record()
        }),
        ..setup()
    }
}

#[tokio::test]
async fn an_address_change_without_the_second_factor_uses_nothing_up() {
    let rig = two_factor_setup().rig();

    let error = rig.handler.handle(address_change()).await.unwrap_err();

    assert!(matches!(
        error,
        UpdateUserError::StepUp(StepUpError::CodeRequired)
    ));
    assert!(rig.limiter.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_address_change_over_the_limit_does_not_look_at_the_code() {
    let mut setup = two_factor_setup();
    setup.limiter.refusal = Some(
        SignupMailLimitReached {
            scope: MailLimitScope::Client,
            retry_after: Duration::from_hours(1),
        }
        .into(),
    );
    let rig = setup.rig();

    let error = rig
        .handler
        .handle(UpdateUser {
            two_factor_code: Some("no-code-at-all".to_owned()),
            ..address_change()
        })
        .await
        .unwrap_err();

    assert!(matches!(error, UpdateUserError::MailLimit(_)));
}
