use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde_json::Value;
use shared_domain::port::outbox::OutboxMessage;
use shared_domain::{AuditKind, AuditSubject, Command as _, CommandHandler as _, Locale, Uuid};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::password_reset::{
    ConfirmationError, CredentialResetHook, PasswordResetConfirmation, PasswordResetConfirmer,
    PasswordResetToken, ResetTransaction, TokenRefusal,
};
use user_domain::user::User;

use super::{
    ConfirmPasswordReset, ConfirmPasswordResetError, ConfirmPasswordResetHandler,
    ConfirmPasswordResetPorts,
};
use crate::command::sign_in::doubles::{CountingLockout, FixedTokens, PlainHasher, RecordedAudit};
use crate::credential_reset::CredentialResetHooks;

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const TOPIC: &str = "user.events.v1";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(1_700_000_000))
        .unwrap()
}

/// A minute after the issue of the good token.
fn later() -> SystemTime {
    now().checked_add(Duration::from_secs(60)).unwrap()
}

fn owner() -> Uuid {
    Uuid::parse(OWNER).unwrap()
}

fn token_of(token: &str, issued: SystemTime) -> PasswordResetToken {
    PasswordResetToken::issue(
        format!("digest:{token}"),
        owner(),
        issued,
        Duration::from_hours(1),
    )
}

/// What the transaction was asked to apply.
#[derive(Debug, Clone, Default)]
struct Applied {
    token_hash: String,
    password_hash: String,
    when: Option<SystemTime>,
    outbox: Vec<OutboxMessage>,
    revocation: Option<OutboxMessage>,
    mails: Vec<(String, String, String, bool)>,
    languages: Vec<Locale>,
    hooks: Vec<String>,
}

/// How the transaction ends.
#[derive(Debug, Clone, Copy)]
enum Outcome {
    Applied(u64),
    Refused(TokenRefusal),
    Gone,
    Unavailable,
}

#[derive(Debug)]
struct Confirmer {
    token: Option<PasswordResetToken>,
    find_fails: bool,
    outcome: Outcome,
    applied: Mutex<Vec<Applied>>,
}

impl Confirmer {
    fn new(token: Option<PasswordResetToken>, outcome: Outcome) -> Arc<Self> {
        Arc::new(Self {
            token,
            find_fails: false,
            outcome,
            applied: Mutex::default(),
        })
    }

    fn applied(&self) -> Vec<Applied> {
        lock(&self.applied).clone()
    }
}

struct Transaction;

impl ResetTransaction for Transaction {
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[async_trait]
impl PasswordResetConfirmer for Confirmer {
    async fn find(
        &self,
        token_hash: &str,
    ) -> Result<Option<PasswordResetToken>, ConfirmationError> {
        if self.find_fails {
            return Err(ConfirmationError::Unavailable);
        }
        Ok(self
            .token
            .clone()
            .filter(|token| token.token_hash == token_hash))
    }

    async fn confirm(
        &self,
        confirmation: &PasswordResetConfirmation,
        hooks: &[Arc<dyn CredentialResetHook>],
    ) -> Result<u64, ConfirmationError> {
        let revoked = match self.outcome {
            Outcome::Applied(count) => count,
            Outcome::Refused(refusal) => return Err(ConfirmationError::Refused(refusal)),
            Outcome::Gone => return Err(ConfirmationError::UserGone),
            Outcome::Unavailable => return Err(ConfirmationError::Unavailable),
        };
        let mut transaction = Transaction;
        let mut ran = Vec::new();
        for hook in hooks {
            hook.reset(&mut transaction, &confirmation.user)
                .await
                .map_err(ConfirmationError::Hook)?;
            ran.push(format!("{hook:?}"));
        }
        lock(&self.applied).push(Applied {
            token_hash: confirmation.token_hash.clone(),
            password_hash: confirmation.user.password_hash().to_owned(),
            when: Some(confirmation.now),
            outbox: confirmation.outbox.clone(),
            revocation: Some((confirmation.revocation)(revoked).unwrap()),
            mails: confirmation
                .mails
                .iter()
                .map(|mail| {
                    (
                        mail.recipient.clone(),
                        mail.subject_key.clone(),
                        mail.text_key.clone(),
                        mail.token.is_none(),
                    )
                })
                .collect(),
            languages: confirmation.mails.iter().map(|mail| mail.locale).collect(),
            hooks: ran,
        });
        Ok(revoked)
    }
}

struct Hook {
    name: &'static str,
    fails: bool,
}

impl std::fmt::Debug for Hook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

#[async_trait]
impl CredentialResetHook for Hook {
    async fn reset(
        &self,
        _transaction: &mut dyn ResetTransaction,
        user: &User,
    ) -> Result<(), shared_domain::BoxError> {
        assert_eq!(user.id(), owner());
        if self.fails {
            Err("hook failed".into())
        } else {
            Ok(())
        }
    }
}

struct Fixture {
    handler: ConfirmPasswordResetHandler,
    confirmer: Arc<Confirmer>,
    lockout: Arc<CountingLockout>,
    audit: Arc<RecordedAudit>,
}

struct Setup {
    users: InMemoryUsers,
    confirmer: Arc<Confirmer>,
    hooks: CredentialResetHooks,
    hashing_fails: bool,
    lockout_fails: bool,
}

impl Setup {
    fn new() -> Self {
        Self {
            users: InMemoryUsers::new().with(record(OWNER, "Owner@Example.com")),
            confirmer: Confirmer::new(Some(token_of("good", now())), Outcome::Applied(3)),
            hooks: CredentialResetHooks::new(),
            hashing_fails: false,
            lockout_fails: false,
        }
    }

    fn build(self) -> Fixture {
        let lockout = Arc::new(CountingLockout {
            failing: self.lockout_fails,
            ..CountingLockout::new(20)
        });
        *lock(&lockout.failures) = 7;
        let audit = Arc::new(RecordedAudit::default());
        let handler = ConfirmPasswordResetHandler::new(ConfirmPasswordResetPorts {
            users: Arc::new(self.users),
            confirmer: Arc::<Confirmer>::clone(&self.confirmer),
            hooks: self.hooks,
            hasher: Arc::new(PlainHasher {
                failing: self.hashing_fails,
            }),
            token_hash: Arc::new(FixedTokens),
            lockout: Arc::<CountingLockout>::clone(&lockout),
            clock: Arc::new(FakeClock::at(later())),
            ids: Arc::new(SequenceUuidGenerator::starting_at(100)),
            audit: Arc::<RecordedAudit>::clone(&audit),
            events_topic: TOPIC.to_owned(),
        });
        Fixture {
            handler,
            confirmer: self.confirmer,
            lockout,
            audit,
        }
    }
}

fn command(token: &str) -> ConfirmPasswordReset {
    ConfirmPasswordReset {
        locale: Locale::En,
        token: token.to_owned(),
        new_password: "passWORD2".to_owned(),
    }
}

fn payload(message: &OutboxMessage) -> Value {
    serde_json::from_str(&message.payload).unwrap()
}

#[test]
fn the_command_has_its_bus_name_and_hides_its_secrets() {
    assert_eq!(ConfirmPasswordReset::NAME, "ConfirmPasswordReset");
    let text = format!("{:?}", command("secret-token"));

    assert!(!text.contains("secret-token"));
    assert!(!text.contains("passWORD2"));
}

#[tokio::test]
async fn a_valid_token_replaces_the_password_with_the_hash_of_the_new_one() {
    let fixture = Setup::new().build();

    fixture.handler.handle(command("good")).await.unwrap();

    let applied = fixture.confirmer.applied();
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].token_hash, "digest:good");
    assert_eq!(applied[0].password_hash, "plain:passWORD2");
    assert_eq!(applied[0].when, Some(later()));
}

#[tokio::test]
async fn the_events_are_written_with_the_revocation_first_and_the_user_id_only() {
    let fixture = Setup::new().build();

    fixture.handler.handle(command("good")).await.unwrap();

    let applied = fixture.confirmer.applied().remove(0);
    let revocation = applied.revocation.unwrap();
    assert_eq!(revocation.event_type, "user.all_sessions_revoked");
    assert_eq!(revocation.topic, TOPIC);
    assert_eq!(revocation.key, OWNER);
    let data = payload(&revocation);
    assert_eq!(data["data"]["userId"], OWNER);
    assert_eq!(data["data"]["reason"], "password_reset");
    assert_eq!(data["data"]["revokedCount"], 3);
    let types: Vec<&str> = applied
        .outbox
        .iter()
        .map(|message| message.event_type.as_str())
        .collect();
    assert_eq!(types, ["user.password_reset_confirmed", "user.updated"]);
    for message in &applied.outbox {
        assert_eq!(message.topic, TOPIC);
        assert_eq!(message.key, OWNER);
        let data = payload(message);
        assert_eq!(data["data"]["userId"], OWNER);
        assert!(!message.payload.contains("example.com"));
        assert!(!message.payload.contains("passWORD2"));
        assert!(!message.payload.contains("good"));
    }
    assert_eq!(applied.outbox[0].id, applied.outbox[1].id);
    assert_ne!(applied.outbox[0].id, revocation.id);
}

#[tokio::test]
async fn the_owner_gets_a_notice_mail_without_a_token() {
    let fixture = Setup::new().build();

    fixture.handler.handle(command("good")).await.unwrap();

    assert_eq!(
        fixture.confirmer.applied()[0].mails,
        [(
            "Owner@Example.com".to_owned(),
            "email.password.reset.confirmed.subject".to_owned(),
            "email.password.reset.confirmed.text".to_owned(),
            true
        )]
    );
}

#[tokio::test]
async fn the_notice_mail_is_in_the_language_of_the_request() {
    for locale in Locale::ALL {
        let fixture = Setup::new().build();

        fixture
            .handler
            .handle(ConfirmPasswordReset {
                locale,
                ..command("good")
            })
            .await
            .unwrap();

        assert_eq!(fixture.confirmer.applied()[0].languages, [locale]);
    }
}

#[tokio::test]
async fn the_registered_hooks_run_in_the_transaction_in_order() {
    let mut setup = Setup::new();
    setup.hooks = CredentialResetHooks::new()
        .with(Arc::new(Hook {
            name: "first",
            fails: false,
        }))
        .with(Arc::new(Hook {
            name: "second",
            fails: false,
        }));
    let fixture = setup.build();

    fixture.handler.handle(command("good")).await.unwrap();

    let hooks = fixture.confirmer.applied().remove(0).hooks;
    assert_eq!(hooks.len(), 2);
    assert!(hooks[0].contains("first") && hooks[1].contains("second"));
}

#[tokio::test]
async fn a_failing_hook_fails_the_confirmation_and_clears_nothing() {
    let mut setup = Setup::new();
    setup.hooks = CredentialResetHooks::new().with(Arc::new(Hook {
        name: "broken",
        fails: true,
    }));
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(
        error,
        ConfirmPasswordResetError::Store(ConfirmationError::Hook(_))
    ));
    assert!(fixture.confirmer.applied().is_empty());
    assert_eq!(fixture.lockout.count(), 7);
    assert_eq!(fixture.audit.events().len(), 0);
}

#[tokio::test]
async fn a_confirmed_reset_clears_the_lockout_and_is_audited() {
    let fixture = Setup::new().build();

    fixture.handler.handle(command("good")).await.unwrap();

    assert_eq!(fixture.lockout.count(), 0);
    let audited = fixture.audit.events();
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].kind, AuditKind::PasswordResetCompleted);
    assert_eq!(audited[0].subject, AuditSubject::User(owner()));
}

#[tokio::test]
async fn a_lockout_store_that_fails_after_the_commit_does_not_fail_the_reset() {
    let mut setup = Setup::new();
    setup.lockout_fails = true;
    let fixture = setup.build();
    let (recorder, _guard) = test_support::log::LogRecorder::install();

    fixture.handler.handle(command("good")).await.unwrap();

    assert_eq!(fixture.confirmer.applied().len(), 1);
    assert_eq!(fixture.audit.events().len(), 1);
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "the failed sign-ins of a reset account could not be cleared"
    );
}

#[tokio::test]
async fn an_unknown_token_is_not_found_and_nothing_is_written() {
    let fixture = Setup::new().build();

    let error = fixture.handler.handle(command("other")).await.unwrap_err();

    assert!(matches!(
        error,
        ConfirmPasswordResetError::Token(TokenRefusal::NotFound)
    ));
    assert!(fixture.confirmer.applied().is_empty());
    assert_eq!(fixture.lockout.count(), 7);
}

#[tokio::test]
async fn an_expired_token_is_refused_before_the_password_is_hashed() {
    let mut setup = Setup::new();
    setup.confirmer = Confirmer::new(
        Some(token_of(
            "good",
            now().checked_sub(Duration::from_hours(2)).unwrap(),
        )),
        Outcome::Applied(0),
    );
    setup.hashing_fails = true;
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(
        error,
        ConfirmPasswordResetError::Token(TokenRefusal::Expired)
    ));
}

#[tokio::test]
async fn a_used_token_is_refused() {
    let mut used = token_of("good", now());
    used.mark_used();
    let mut setup = Setup::new();
    setup.confirmer = Confirmer::new(Some(used), Outcome::Applied(0));
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(
        error,
        ConfirmPasswordResetError::Token(TokenRefusal::AlreadyUsed)
    ));
}

#[tokio::test]
async fn a_token_of_a_missing_account_is_a_missing_user() {
    let mut setup = Setup::new();
    setup.users = InMemoryUsers::new();
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(error, ConfirmPasswordResetError::UserNotFound));
}

#[tokio::test]
async fn an_account_removed_while_the_reset_ran_is_a_missing_user() {
    let mut setup = Setup::new();
    setup.confirmer = Confirmer::new(Some(token_of("good", now())), Outcome::Gone);
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(error, ConfirmPasswordResetError::UserNotFound));
}

#[tokio::test]
async fn a_token_that_another_confirmation_used_first_is_refused() {
    let mut setup = Setup::new();
    setup.confirmer = Confirmer::new(
        Some(token_of("good", now())),
        Outcome::Refused(TokenRefusal::AlreadyUsed),
    );
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(
        error,
        ConfirmPasswordResetError::Token(TokenRefusal::AlreadyUsed)
    ));
    assert_eq!(fixture.lockout.count(), 7);
}

#[tokio::test]
async fn a_store_that_fails_is_a_store_failure() {
    let mut setup = Setup::new();
    setup.confirmer = Confirmer::new(Some(token_of("good", now())), Outcome::Unavailable);
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(
        error,
        ConfirmPasswordResetError::Store(ConfirmationError::Unavailable)
    ));
}

#[tokio::test]
async fn a_token_lookup_that_fails_is_a_store_failure() {
    let mut setup = Setup::new();
    let mut confirmer = Confirmer::new(None, Outcome::Applied(0));
    Arc::get_mut(&mut confirmer).unwrap().find_fails = true;
    setup.confirmer = confirmer;
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(
        error,
        ConfirmPasswordResetError::Store(ConfirmationError::Unavailable)
    ));
}

#[tokio::test]
async fn an_unreadable_user_store_is_a_user_failure() {
    let mut setup = Setup::new();
    setup.users = InMemoryUsers::failing();
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(error, ConfirmPasswordResetError::Users(_)));
}

#[tokio::test]
async fn a_hasher_that_fails_is_a_hashing_failure() {
    let mut setup = Setup::new();
    setup.hashing_fails = true;
    let fixture = setup.build();

    let error = fixture.handler.handle(command("good")).await.unwrap_err();

    assert!(matches!(error, ConfirmPasswordResetError::Hashing(_)));
    assert!(fixture.confirmer.applied().is_empty());
}
