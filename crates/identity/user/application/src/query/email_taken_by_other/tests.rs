use std::sync::Arc;

use shared_domain::QueryHandler as _;
use test_support::users::{InMemoryUsers, record};

use super::{EmailTakenByOther, EmailTakenByOtherHandler};
use crate::error::UserReadError;

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";

fn handler() -> EmailTakenByOtherHandler {
    EmailTakenByOtherHandler::new(Arc::new(
        InMemoryUsers::new()
            .with(record(OWNER, "owner@example.com"))
            .with(record(OTHER, "other@example.com")),
    ))
}

async fn taken(email: &str, except: &str) -> bool {
    handler()
        .handle(EmailTakenByOther {
            email: email.to_owned(),
            except_user_id: except.to_owned(),
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn the_address_of_another_account_is_taken_in_any_case() {
    assert!(taken("other@example.com", OWNER).await);
    assert!(taken("  OTHER@Example.com ", OWNER).await);
}

#[tokio::test]
async fn the_own_address_is_free_in_any_case() {
    assert!(!taken("owner@example.com", OWNER).await);
    assert!(!taken("Owner@Example.com", OWNER).await);
}

#[tokio::test]
async fn an_unused_or_blank_address_is_free() {
    assert!(!taken("new@example.com", OWNER).await);
    assert!(!taken("   ", OWNER).await);
}

#[tokio::test]
async fn an_unparsable_identifier_excludes_nobody() {
    assert!(taken("owner@example.com", "not-a-uuid").await);
}

#[tokio::test]
async fn an_unavailable_store_is_an_error() {
    let handler = EmailTakenByOtherHandler::new(Arc::new(InMemoryUsers::failing()));

    let result = handler
        .handle(EmailTakenByOther {
            email: "a@example.com".to_owned(),
            except_user_id: OWNER.to_owned(),
        })
        .await;

    assert!(matches!(result, Err(UserReadError::Unavailable(_))));
}
