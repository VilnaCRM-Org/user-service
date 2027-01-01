use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::{Command as _, CommandHandler as _, Locale, Uuid};
use test_support::clock::FakeClock;
use test_support::confirmations::InMemoryConfirmations;
use test_support::id::SequenceUuidGenerator;
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::Principal;
use user_domain::confirmation::ConfirmationToken;
use user_domain::credential::{TokenGenerator, TokenHash};

use super::{
    EVENT_TYPE, ResendConfirmation, ResendConfirmationError, ResendConfirmationHandler,
    ResendConfirmationPorts,
};
use crate::testing::signed_in;

const USER: &str = "8be90127-9840-4235-a6da-39b8debfb222";

#[derive(Debug)]
struct Tokens;

impl TokenGenerator for Tokens {
    fn generate(&self, byte_length: usize) -> String {
        "cd".repeat(byte_length)
    }

    fn generate_url_safe(&self, byte_length: usize) -> String {
        "cd".repeat(byte_length)
    }
}

impl TokenHash for Tokens {
    fn digest(&self, token: &str) -> String {
        format!("digest-of-{}", token.len())
    }

    fn matches(&self, candidate: &str, stored_hash: &str) -> bool {
        self.digest(candidate) == stored_hash
    }
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

fn user_id() -> Uuid {
    Uuid::parse(USER).unwrap()
}

fn stored(times_sent: u32, allowed: u64, expires: u64) -> ConfirmationToken {
    ConfirmationToken {
        token_hash: "old-digest".to_owned(),
        user_id: user_id(),
        email: "a@b.co".to_owned(),
        times_sent,
        allowed_to_send_after: at(allowed),
        expires_at: at(expires),
    }
}

fn handler(
    users: InMemoryUsers,
    confirmations: &Arc<InMemoryConfirmations>,
    now: SystemTime,
) -> ResendConfirmationHandler {
    ResendConfirmationHandler::new(
        ResendConfirmationPorts {
            users: Arc::new(users),
            confirmations: Arc::<InMemoryConfirmations>::clone(confirmations),
            tokens: Arc::new(Tokens),
            token_hash: Arc::new(Tokens),
            clock: Arc::new(FakeClock::at(now)),
            ids: Arc::new(SequenceUuidGenerator::starting_at(100)),
        },
        "https://app.example.com".to_owned(),
    )
}

fn users() -> InMemoryUsers {
    InMemoryUsers::new().with(record(USER, "a@b.co"))
}

fn command(caller: Option<Principal>) -> ResendConfirmation {
    ResendConfirmation {
        id: USER.to_owned(),
        caller,
        locale: Locale::En,
    }
}

fn owner() -> Principal {
    signed_in(USER)
}

#[test]
fn the_command_has_its_bus_name() {
    assert_eq!(ResendConfirmation::NAME, "ResendConfirmation");
}

#[tokio::test]
async fn a_user_without_a_token_gets_a_first_token_and_its_mail() {
    let confirmations = Arc::new(InMemoryConfirmations::new());
    let handler = handler(users(), &confirmations, at(1_000));

    handler.handle(command(Some(owner()))).await.unwrap();

    let stored = confirmations.token_of(user_id()).unwrap();
    assert_eq!(stored.token_hash, "digest-of-64");
    assert_eq!(stored.times_sent, 1);
    assert_eq!(stored.allowed_to_send_after, at(1_060));
    assert_eq!(stored.email, "a@b.co");
    let [replacement] = confirmations.replacements().try_into().unwrap();
    assert!(replacement.previous.is_none());
    let [mail] = replacement.mails.try_into().unwrap();
    assert_eq!(mail.recipient, "a@b.co");
    assert_eq!(mail.key.event_type, EVENT_TYPE);
    assert_eq!(mail.key.subscriber, "confirmation_email");
    assert_eq!(
        mail.variables["confirmationUrl"],
        format!(
            "https://app.example.com/confirm-email?token={}&lang=en",
            "cd".repeat(32)
        )
    );
    assert_eq!(mail.token.unwrap().hash, "digest-of-64");
}

#[tokio::test]
async fn the_mail_and_its_link_are_in_the_language_of_the_request_that_asks_for_it() {
    for (locale, parameter) in [(Locale::En, "&lang=en"), (Locale::Uk, "&lang=uk")] {
        let confirmations = Arc::new(InMemoryConfirmations::new());
        let handler = handler(users(), &confirmations, at(1_000));

        handler
            .handle(ResendConfirmation {
                locale,
                ..command(Some(owner()))
            })
            .await
            .unwrap();

        let mail = &confirmations.replacements()[0].mails[0];
        assert_eq!(mail.locale, locale);
        assert!(mail.variables["confirmationUrl"].ends_with(parameter));
    }
}

#[tokio::test]
async fn a_resend_after_the_wait_replaces_the_token_and_walks_the_backoff() {
    let confirmations = Arc::new(InMemoryConfirmations::new().with(stored(2, 1_000, 90_000)));
    let handler = handler(users(), &confirmations, at(1_001));

    handler.handle(command(Some(owner()))).await.unwrap();

    assert!(confirmations.token("old-digest").is_none());
    let stored = confirmations.token_of(user_id()).unwrap();
    assert_eq!(stored.token_hash, "digest-of-64");
    assert_eq!(stored.times_sent, 3);
    assert_eq!(stored.allowed_to_send_after, at(1_001 + 180));
}

#[tokio::test]
async fn a_resend_before_the_wait_is_refused_with_the_moment_and_changes_nothing() {
    let confirmations = Arc::new(InMemoryConfirmations::new().with(stored(1, 1_060, 90_000)));
    let handler = handler(users(), &confirmations, at(1_000));

    let error = handler.handle(command(Some(owner()))).await.unwrap_err();

    assert!(matches!(
        error,
        ResendConfirmationError::TooSoon(refusal) if refusal.retry_at == at(1_060)
    ));
    assert_eq!(confirmations.replacements().len(), 0);
    assert!(confirmations.token("old-digest").is_some());
}

#[tokio::test]
async fn an_unknown_user_is_not_found() {
    let confirmations = Arc::new(InMemoryConfirmations::new());
    let handler = handler(InMemoryUsers::new(), &confirmations, at(1_000));

    assert_eq!(
        handler.handle(command(Some(owner()))).await.unwrap_err(),
        ResendConfirmationError::UserNotFound
    );
}

#[tokio::test]
async fn another_user_and_an_anonymous_caller_are_refused() {
    let confirmations = Arc::new(InMemoryConfirmations::new());
    let handler = handler(users(), &confirmations, at(1_000));

    let other = handler
        .handle(command(Some(signed_in(
            "8be90127-9840-4235-a6da-39b8debfb999",
        ))))
        .await
        .unwrap_err();
    let anonymous = handler.handle(command(None)).await.unwrap_err();

    assert_eq!(other, ResendConfirmationError::Forbidden);
    assert_eq!(anonymous, ResendConfirmationError::Forbidden);
    assert_eq!(confirmations.replacements().len(), 0);
}

#[tokio::test]
async fn a_token_that_another_resend_took_is_decided_again() {
    // The first read sees no token, but the store already holds one: the swap loses, the second
    // round reads it and refuses as too soon.
    let confirmations = Arc::new(InMemoryConfirmations::new());
    let handler = handler(users(), &confirmations, at(1_000));
    handler.handle(command(Some(owner()))).await.unwrap();

    let error = handler.handle(command(Some(owner()))).await.unwrap_err();

    assert!(matches!(error, ResendConfirmationError::TooSoon(_)));
    assert_eq!(confirmations.replacements().len(), 1);
}

#[tokio::test]
async fn a_swap_that_keeps_losing_gives_up_as_unavailable() {
    let confirmations = Arc::new(InMemoryConfirmations::new().losing_replacements());
    let handler = handler(users(), &confirmations, at(1_000));

    let error = handler.handle(command(Some(owner()))).await.unwrap_err();

    assert!(matches!(error, ResendConfirmationError::Store(_)));
}

#[tokio::test]
async fn a_failing_store_is_reported() {
    let confirmations = Arc::new(InMemoryConfirmations::failing());
    let handler = handler(users(), &confirmations, at(1_000));
    let broken = handler.handle(command(Some(owner()))).await.unwrap_err();
    let without_users = self::handler(
        InMemoryUsers::failing(),
        &Arc::new(InMemoryConfirmations::new()),
        at(1_000),
    )
    .handle(command(Some(owner())))
    .await
    .unwrap_err();

    assert!(matches!(broken, ResendConfirmationError::Store(_)));
    assert!(matches!(without_users, ResendConfirmationError::Store(_)));
}
