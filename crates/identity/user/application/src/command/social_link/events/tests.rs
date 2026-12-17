use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use user_domain::social::{EventsFailed, SocialProvider};

use super::{Change, SocialEvents};
use crate::command::social_link::doubles::{RecordedEvents, events};
use crate::command::two_factor::doubles::{SESSION_ID, TOPIC, USER_ID};

#[tokio::test]
async fn a_link_is_published_with_the_user_the_provider_and_the_session() {
    let sink = Arc::new(RecordedEvents::default());

    events(Arc::<RecordedEvents>::clone(&sink))
        .publish(Change::Linked, USER_ID, SocialProvider::Github, SESSION_ID)
        .await
        .unwrap();

    let messages = sink.messages.lock().unwrap().clone();
    let [message] = messages.as_slice() else {
        panic!("expected one message");
    };
    assert_eq!(message.topic, TOPIC);
    assert_eq!(message.key, USER_ID);
    assert_eq!(message.event_type, "oauth.social_identity_linked");
    let payload: Value = serde_json::from_str(&message.payload).unwrap();
    assert_eq!(payload["type"], "oauth.social_identity_linked");
    assert_eq!(payload["data"]["userId"], USER_ID);
    assert_eq!(payload["data"]["provider"], "github");
    assert_eq!(payload["data"]["sessionId"], SESSION_ID);
    assert!(!message.payload.contains("gh-1"));
}

#[tokio::test]
async fn an_unlink_has_its_own_event_type() {
    let sink = Arc::new(RecordedEvents::default());

    events(Arc::<RecordedEvents>::clone(&sink))
        .publish(
            Change::Unlinked,
            USER_ID,
            SocialProvider::Github,
            SESSION_ID,
        )
        .await
        .unwrap();

    assert_eq!(sink.types(), vec!["oauth.social_identity_unlinked"]);
}

#[tokio::test]
async fn an_event_that_cannot_be_built_or_stored_is_refused() {
    let sink = Arc::new(RecordedEvents::default());
    let publisher = events(Arc::<RecordedEvents>::clone(&sink));
    let invalid = publisher
        .publish(
            Change::Linked,
            "not-an-id",
            SocialProvider::Github,
            SESSION_ID,
        )
        .await;
    assert_eq!(invalid, Err(EventsFailed));

    let before_epoch = SocialEvents::new(
        Arc::<RecordedEvents>::clone(&sink),
        TOPIC.to_owned(),
        Arc::new(FakeClock::at(
            SystemTime::UNIX_EPOCH
                .checked_sub(Duration::from_secs(1))
                .unwrap(),
        )),
        Arc::new(SequenceUuidGenerator::starting_at(1)),
    );
    let unwritable = before_epoch
        .publish(Change::Linked, USER_ID, SocialProvider::Github, SESSION_ID)
        .await;
    assert_eq!(unwritable, Err(EventsFailed));

    let failing = Arc::new(RecordedEvents {
        failing: true,
        ..RecordedEvents::default()
    });
    let refused = events(failing)
        .publish(Change::Linked, USER_ID, SocialProvider::Github, SESSION_ID)
        .await;
    assert_eq!(refused, Err(EventsFailed));
    assert_eq!(sink.types().len(), 0);
}

#[test]
fn the_event_names_the_user_as_its_aggregate() {
    use shared_domain::DomainEvent as _;
    let event = super::SocialIdentityChanged {
        change: Change::Linked,
        event_id: shared_domain::Uuid::parse(USER_ID).unwrap(),
        occurred_at: SystemTime::UNIX_EPOCH,
        user_id: shared_domain::Uuid::parse(USER_ID).unwrap(),
        provider: SocialProvider::Github,
        session_id: SESSION_ID.to_owned(),
    };

    assert_eq!(event.aggregate_id().to_string(), USER_ID);
    assert_eq!(event.event_id().to_string(), USER_ID);
    assert_eq!(event.occurred_at(), SystemTime::UNIX_EPOCH);
}
