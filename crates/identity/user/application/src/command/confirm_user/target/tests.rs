use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::{Query as _, QueryHandler as _, Uuid};
use test_support::clock::FakeClock;
use test_support::confirmations::InMemoryConfirmations;
use test_support::users::{InMemoryUsers, record};
use user_domain::confirmation::ConfirmationToken;
use user_domain::credential::TokenHash;
use user_domain::user::UserRecord;

use super::{ConfirmationTarget, ConfirmationTargetHandler, TokenLookup};
use crate::command::confirm_user::ConfirmUserError;
use crate::query::get_user::AvatarUrls;

const USER: &str = "8be90127-9840-4235-a6da-39b8debfb223";

#[derive(Debug)]
struct Digest;

impl TokenHash for Digest {
    fn digest(&self, token: &str) -> String {
        format!("digest-{token}")
    }

    fn matches(&self, candidate: &str, stored_hash: &str) -> bool {
        self.digest(candidate) == stored_hash
    }
}

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(1_000_000))
        .unwrap()
}

fn stored(email: &str, expires_in: u64) -> ConfirmationToken {
    ConfirmationToken {
        token_hash: "digest-secret".to_owned(),
        user_id: Uuid::parse(USER).unwrap(),
        email: email.to_owned(),
        times_sent: 1,
        allowed_to_send_after: now(),
        expires_at: now().checked_add(Duration::from_secs(expires_in)).unwrap(),
    }
}

fn unconfirmed() -> UserRecord {
    UserRecord {
        confirmed: false,
        ..record(USER, "a@b.co")
    }
}

fn lookup(users: InMemoryUsers, confirmations: InMemoryConfirmations) -> TokenLookup {
    TokenLookup::new(
        Arc::new(users),
        Arc::new(confirmations),
        Arc::new(Digest),
        Arc::new(FakeClock::at(now())),
    )
}

fn target() -> ConfirmationTarget {
    ConfirmationTarget {
        token: "secret".to_owned(),
    }
}

#[tokio::test]
async fn a_live_token_finds_itself_and_its_account() {
    let lookup = lookup(
        InMemoryUsers::new().with(unconfirmed()),
        InMemoryConfirmations::new().with(stored("a@b.co", 60)),
    );

    let (token, user) = lookup.find("secret").await.unwrap();

    assert_eq!(token.token_hash, "digest-secret");
    assert_eq!(user.email(), "a@b.co");
}

#[tokio::test]
async fn a_token_without_a_stored_digest_is_not_found() {
    let lookup = lookup(
        InMemoryUsers::new().with(unconfirmed()),
        InMemoryConfirmations::new(),
    );

    assert_eq!(
        lookup.find("secret").await.unwrap_err(),
        ConfirmUserError::TokenNotFound
    );
}

#[tokio::test]
async fn a_token_of_an_account_that_is_gone_says_so() {
    let lookup = lookup(
        InMemoryUsers::new(),
        InMemoryConfirmations::new().with(stored("a@b.co", 60)),
    );

    assert_eq!(
        lookup.find("secret").await.unwrap_err(),
        ConfirmUserError::UserNotFound
    );
}

#[tokio::test]
async fn an_expired_token_and_one_for_another_address_are_not_found() {
    let expired = lookup(
        InMemoryUsers::new().with(unconfirmed()),
        InMemoryConfirmations::new().with(stored("a@b.co", 0)),
    );
    let moved = lookup(
        InMemoryUsers::new().with(unconfirmed()),
        InMemoryConfirmations::new().with(stored("old@b.co", 60)),
    );

    assert_eq!(
        expired.find("secret").await.unwrap_err(),
        ConfirmUserError::TokenNotFound
    );
    assert_eq!(
        moved.find("secret").await.unwrap_err(),
        ConfirmUserError::TokenNotFound
    );
}

#[tokio::test]
async fn a_failing_store_is_reported() {
    let lookup = lookup(
        InMemoryUsers::new().with(unconfirmed()),
        InMemoryConfirmations::failing(),
    );

    assert!(matches!(
        lookup.find("secret").await.unwrap_err(),
        ConfirmUserError::Store(_)
    ));
}

#[tokio::test]
async fn the_handler_answers_the_view_and_what_the_confirmation_needs() {
    let handler = ConfirmationTargetHandler::new(
        lookup(
            InMemoryUsers::new().with(unconfirmed()),
            InMemoryConfirmations::new().with(stored("a@b.co", 60)),
        ),
        AvatarUrls::new("https://cdn.example.com", ""),
    );

    let found = handler.handle(target()).await.unwrap();

    assert_eq!(found.view.email, "a@b.co");
    assert!(!found.view.confirmed);
    assert_eq!(found.token_hash, "digest-secret");
    assert_eq!(found.user, unconfirmed());
}

#[test]
fn the_query_has_its_bus_name_and_hides_the_token() {
    assert_eq!(ConfirmationTarget::NAME, "ConfirmationTarget");
    assert!(!format!("{:?}", target()).contains("secret"));
    assert!(
        format!(
            "{:?}",
            lookup(InMemoryUsers::new(), InMemoryConfirmations::new())
        )
        .contains("TokenLookup")
    );
}
