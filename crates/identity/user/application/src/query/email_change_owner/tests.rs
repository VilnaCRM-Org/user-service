use std::sync::Arc;

use shared_domain::QueryHandler as _;
use user_domain::email_change::{EmailChangeError, RequestKind};

use super::{EmailChangeOwner, EmailChangeOwnerHandler};
use crate::command::email_change::EmailChangeTokenError;
use crate::command::email_change::doubles::{FakeEmailChanges, OWNER};
use crate::command::sign_in::doubles::FixedTokens;
use user_domain::email_change::Settlement;

fn query() -> EmailChangeOwner {
    EmailChangeOwner {
        kind: RequestKind::Confirm,
        token: "secret".to_owned(),
    }
}

fn handler(store: FakeEmailChanges) -> EmailChangeOwnerHandler {
    EmailChangeOwnerHandler::new(Arc::new(store), Arc::new(FixedTokens))
}

#[tokio::test]
async fn the_owner_of_the_request_is_the_account() {
    let owner = handler(FakeEmailChanges::settling(Settlement::NotFound))
        .handle(query())
        .await
        .unwrap();

    assert_eq!(owner.to_string(), OWNER);
}

#[tokio::test]
async fn a_token_that_no_request_holds_is_not_found() {
    let mut store = FakeEmailChanges::settling(Settlement::NotFound);
    store.owner = Ok(None);

    let result = handler(store).handle(query()).await;

    assert!(matches!(result, Err(EmailChangeTokenError::TokenNotFound)));
}

#[tokio::test]
async fn a_failed_store_is_a_store_error() {
    let mut store = FakeEmailChanges::settling(Settlement::NotFound);
    store.owner = Err(EmailChangeError::Unavailable);

    let result = handler(store).handle(query()).await;

    assert!(matches!(result, Err(EmailChangeTokenError::Store(_))));
}

#[test]
fn the_debug_form_leaves_the_token_out() {
    assert_eq!(
        format!("{:?}", query()),
        "EmailChangeOwner { kind: Confirm, .. }"
    );
}
