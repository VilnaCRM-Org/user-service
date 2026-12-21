use std::sync::Arc;

use shared_domain::{Query as _, QueryHandler as _};
use test_support::users::{InMemoryUsers, record};
use user_domain::user::UserRepositoryError;

use super::{EmailTaken, EmailTakenHandler};
use crate::error::UserReadError;

fn handler(users: InMemoryUsers) -> EmailTakenHandler {
    EmailTakenHandler::new(Arc::new(users))
}

fn ask(email: &str) -> EmailTaken {
    EmailTaken {
        email: email.to_owned(),
    }
}

#[test]
fn the_query_has_its_bus_name() {
    assert_eq!(EmailTaken::NAME, "EmailTaken");
}

#[tokio::test]
async fn an_address_is_taken_whatever_its_case_or_its_edges() {
    let users = InMemoryUsers::new().with(record(
        "8be90127-9840-4235-a6da-39b8debfb220",
        "Owner@Example.com",
    ));

    let taken = handler(users).handle(ask("  owner@example.COM ")).await;

    assert_eq!(taken, Ok(true));
}

#[tokio::test]
async fn another_address_is_free() {
    let users = InMemoryUsers::new().with(record(
        "8be90127-9840-4235-a6da-39b8debfb220",
        "owner@example.com",
    ));

    assert_eq!(
        handler(users).handle(ask("free@example.com")).await,
        Ok(false)
    );
}

#[tokio::test]
async fn an_address_that_is_empty_after_trimming_is_never_taken() {
    let users = InMemoryUsers::new().with(record(
        "8be90127-9840-4235-a6da-39b8debfb220",
        "owner@example.com",
    ));

    assert_eq!(handler(users).handle(ask("   ")).await, Ok(false));
}

#[tokio::test]
async fn a_failing_store_is_unavailable() {
    let error = handler(InMemoryUsers::failing())
        .handle(ask("a@b.co"))
        .await;

    assert_eq!(
        error,
        Err(UserReadError::Unavailable(UserRepositoryError::Unavailable))
    );
}
