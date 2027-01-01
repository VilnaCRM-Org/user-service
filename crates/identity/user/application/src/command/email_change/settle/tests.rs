use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use shared_domain::{AuditKind, Locale, Uuid};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use user_domain::email_change::{EmailChangeError, RequestKind, Settlement};

use super::{EmailChangeSettler, SettlePorts};
use crate::command::email_change::EmailChangeTokenError;
use crate::command::email_change::doubles::{FakeEmailChanges, OWNER};
use crate::command::sign_in::doubles::{FixedTokens, RecordedAudit};

const TOPIC: &str = "user.events.v1";

struct Rig {
    settler: EmailChangeSettler,
    store: Arc<FakeEmailChanges>,
    audit: Arc<RecordedAudit>,
}

fn rig(store: FakeEmailChanges) -> Rig {
    rig_at(store, at(1_000))
}

fn rig_at(store: FakeEmailChanges, now: SystemTime) -> Rig {
    let store = Arc::new(store);
    let audit = Arc::new(RecordedAudit::default());
    let settler = EmailChangeSettler::new(SettlePorts {
        store: Arc::<FakeEmailChanges>::clone(&store),
        token_hash: Arc::new(FixedTokens),
        clock: Arc::new(FakeClock::at(now)),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        audit: Arc::<RecordedAudit>::clone(&audit),
        events_topic: TOPIC.to_owned(),
    });
    Rig {
        settler,
        store,
        audit,
    }
}

fn confirmed() -> Settlement {
    Settlement::Confirmed(Uuid::parse(OWNER).unwrap())
}

fn types(rig: &Rig) -> Vec<String> {
    rig.store
        .only()
        .written
        .unwrap()
        .outbox
        .iter()
        .map(|message| message.event_type.clone())
        .collect()
}

fn data(rig: &Rig, event_type: &str) -> Value {
    let written = rig.store.only().written.unwrap();
    let message = written
        .outbox
        .iter()
        .find(|message| message.event_type == event_type)
        .unwrap();
    let envelope: Value = serde_json::from_str(&message.payload).unwrap();
    envelope["data"].clone()
}

#[tokio::test]
async fn a_confirmation_hashes_the_token_and_settles_it_as_a_confirmation() {
    let rig = rig(FakeEmailChanges::settling(confirmed()));

    rig.settler
        .settle(RequestKind::Confirm, "the-token", Locale::En)
        .await
        .unwrap();

    let presented = rig.store.only();
    assert_eq!(presented.kind, RequestKind::Confirm);
    assert_eq!(presented.token_hash, "digest:the-token");
}

#[tokio::test]
async fn a_confirmation_records_the_change_the_update_and_the_revocation() {
    let rig = rig(FakeEmailChanges::settling(confirmed()));

    rig.settler
        .settle(RequestKind::Confirm, "the-token", Locale::En)
        .await
        .unwrap();

    assert_eq!(
        types(&rig),
        ["email.changed", "user.updated", "user.all_sessions_revoked"]
    );
    let revoked = data(&rig, "user.all_sessions_revoked");
    assert_eq!(revoked["reason"], "email_change");
    assert_eq!(revoked["revokedCount"], 4);
    assert_eq!(revoked["userId"], OWNER);
    assert_eq!(
        data(&rig, "email.changed"),
        serde_json::json!({ "userId": OWNER })
    );
    assert_eq!(
        data(&rig, "user.updated"),
        serde_json::json!({ "userId": OWNER, "fullNameChanged": false })
    );
}

#[tokio::test]
async fn a_confirmation_tells_the_old_address_that_the_account_moved() {
    let rig = rig(FakeEmailChanges::settling(confirmed()));

    rig.settler
        .settle(RequestKind::Confirm, "the-token", Locale::En)
        .await
        .unwrap();

    let mails = rig.store.only().written.unwrap().mails;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].recipient, "old@example.com");
    assert_eq!(mails[0].variables["newEmail"], "new@example.com");
}

#[tokio::test]
async fn a_confirmation_audits_the_revocation_of_the_sessions() {
    let rig = rig(FakeEmailChanges::settling(confirmed()));

    rig.settler
        .settle(RequestKind::Confirm, "the-token", Locale::En)
        .await
        .unwrap();

    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, AuditKind::SessionRevoked);
    assert_eq!(events[0].reason, Some("email_change"));
}

#[tokio::test]
async fn a_cancellation_records_only_the_update_and_writes_no_mail() {
    let rig = rig(FakeEmailChanges::settling(Settlement::Cancelled));

    rig.settler
        .settle(RequestKind::Cancel, "the-token", Locale::En)
        .await
        .unwrap();

    assert_eq!(rig.store.only().kind, RequestKind::Cancel);
    assert_eq!(types(&rig), ["user.updated"]);
    assert_eq!(rig.store.only().written.unwrap().mails.len(), 0);
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_cancellation_leaves_the_previous_address_out_of_the_update() {
    let rig = rig(FakeEmailChanges::settling(Settlement::Cancelled));

    rig.settler
        .settle(RequestKind::Cancel, "the-token", Locale::En)
        .await
        .unwrap();

    let presented = rig.store.only();
    let user = presented.user.unwrap();
    assert_eq!(user.email(), "old@example.com");
}

#[tokio::test]
async fn every_refusal_of_the_store_is_its_own_error() {
    for (settlement, expected) in [
        (Settlement::NotFound, "Email change token not found"),
        (
            Settlement::Superseded,
            "The e-mail change request was superseded",
        ),
        (Settlement::Expired, "Email change token has expired"),
        (
            Settlement::Taken,
            "the address of the e-mail change is already registered",
        ),
    ] {
        let rig = rig(FakeEmailChanges::settling(settlement));

        let error = rig
            .settler
            .settle(RequestKind::Confirm, "the-token", Locale::En)
            .await
            .unwrap_err();

        assert_eq!(error.to_string(), expected);
        assert_eq!(rig.audit.events().len(), 0);
    }
}

#[tokio::test]
async fn a_failed_store_is_a_store_error() {
    let rig = rig(FakeEmailChanges::failing(EmailChangeError::Unavailable));

    let error = rig
        .settler
        .settle(RequestKind::Confirm, "the-token", Locale::En)
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        EmailChangeTokenError::Store(EmailChangeError::Unavailable)
    ));
}

#[tokio::test]
async fn an_event_that_cannot_be_written_is_a_store_error() {
    let rig = rig_at(
        FakeEmailChanges::settling(confirmed()),
        SystemTime::UNIX_EPOCH - Duration::from_secs(3_600),
    );

    let error = rig
        .settler
        .settle(RequestKind::Confirm, "the-token", Locale::En)
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        EmailChangeTokenError::Store(EmailChangeError::Events(_))
    ));
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

#[tokio::test]
async fn the_notice_of_a_confirmation_is_in_the_language_of_the_request() {
    for locale in Locale::ALL {
        let rig = rig(FakeEmailChanges::settling(confirmed()));

        rig.settler
            .settle(RequestKind::Confirm, "the-token", locale)
            .await
            .unwrap();

        assert_eq!(rig.store.only().written.unwrap().mails[0].locale, locale);
    }
}
