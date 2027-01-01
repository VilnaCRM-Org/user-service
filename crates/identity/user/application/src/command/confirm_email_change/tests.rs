use std::sync::Arc;
use std::time::SystemTime;

use shared_domain::{CommandHandler as _, Uuid};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use user_domain::email_change::{RequestKind, Settlement};

use super::{ConfirmEmailChange, ConfirmEmailChangeHandler};
use crate::command::email_change::EmailChangeTokenError;
use crate::command::email_change::doubles::{FakeEmailChanges, OWNER};
use crate::command::email_change::settle::{EmailChangeSettler, SettlePorts};
use crate::command::sign_in::doubles::{FixedTokens, RecordedAudit};

const CLIENT: &str = "203.0.113.7";

fn handler(store: &Arc<FakeEmailChanges>, audit: &Arc<RecordedAudit>) -> ConfirmEmailChangeHandler {
    ConfirmEmailChangeHandler::new(EmailChangeSettler::new(SettlePorts {
        store: Arc::<FakeEmailChanges>::clone(store),
        token_hash: Arc::new(FixedTokens),
        clock: Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH)),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        audit: Arc::<RecordedAudit>::clone(audit),
        events_topic: "user.events.v1".to_owned(),
    }))
}

fn command(token: &str) -> ConfirmEmailChange {
    ConfirmEmailChange {
        token: token.to_owned(),
        client_address: CLIENT.to_owned(),
    }
}

#[tokio::test]
async fn the_token_is_presented_as_a_confirmation_token_from_the_address_of_the_caller() {
    let store = Arc::new(FakeEmailChanges::settling(Settlement::Confirmed(
        Uuid::parse(OWNER).unwrap(),
    )));
    let audit = Arc::new(RecordedAudit::default());

    handler(&store, &audit)
        .handle(command("secret"))
        .await
        .unwrap();

    let presented = store.only();
    assert_eq!(presented.kind, RequestKind::Confirm);
    assert_eq!(presented.token_hash, "digest:secret");
    assert_eq!(audit.events()[0].client_ip, Some(CLIENT.parse().unwrap()));
}

#[tokio::test]
async fn an_unknown_token_is_refused() {
    let store = Arc::new(FakeEmailChanges::settling(Settlement::NotFound));

    let result = handler(&store, &Arc::default())
        .handle(command("secret"))
        .await;

    assert!(matches!(result, Err(EmailChangeTokenError::TokenNotFound)));
}

#[test]
fn the_debug_form_leaves_the_token_out() {
    assert_eq!(
        format!("{:?}", command("secret")),
        "ConfirmEmailChange { .. }"
    );
}
