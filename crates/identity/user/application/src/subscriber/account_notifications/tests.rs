use std::sync::{Arc, Mutex};

use rstest::rstest;
use serde_json::{Value, json};
use shared_application::consumer::{HandlerError, MessageHandler as _};
use shared_domain::port::outbox::OutboxMessage;
use user_domain::notification::{NotificationQueue, NotificationQueueError};

use super::{AccountNotificationSettings, AccountNotifications, EVENT_TYPES};
use crate::subscriber::testing::{USER, message};

#[derive(Debug, Default)]
struct Queue {
    queued: Mutex<Vec<OutboxMessage>>,
    failing: bool,
}

#[async_trait::async_trait]
impl NotificationQueue for Queue {
    async fn queue(&self, message: OutboxMessage) -> Result<(), NotificationQueueError> {
        if self.failing {
            return Err(NotificationQueueError);
        }
        self.queued.lock().unwrap().push(message);
        Ok(())
    }
}

fn subscriber(queue: &Arc<Queue>, enabled: bool) -> AccountNotifications {
    AccountNotifications::new(
        Arc::<Queue>::clone(queue),
        AccountNotificationSettings {
            enabled,
            topic: "notifications".to_owned(),
        },
    )
}

fn only(queue: &Queue) -> Value {
    let queued = queue.queued.lock().unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].topic, "notifications");
    assert_eq!(queued[0].key, USER);
    serde_json::from_str(&queued[0].payload).unwrap()
}

#[test]
fn it_listens_to_eleven_event_types() {
    assert_eq!(EVENT_TYPES.len(), 11);
}

#[rstest]
#[case("password.changed", json!({}), "password_changed")]
#[case("user.password_reset_confirmed", json!({}), "password_reset")]
#[case("email.changed", json!({}), "email_changed")]
#[case("user.updated", json!({ "fullNameChanged": true }), "name_changed")]
#[case("user.two_factor_enabled", json!({}), "two_factor_enabled")]
#[case("user.two_factor_disabled", json!({}), "two_factor_disabled")]
#[case("user.passkey_registered", json!({}), "passkey_registered")]
#[case("user.passkey_removed", json!({}), "passkey_removed")]
#[tokio::test]
async fn an_account_change_queues_one_record_with_its_code(
    #[case] event_type: &str,
    #[case] extra: Value,
    #[case] code: &str,
) {
    let queue = Arc::new(Queue::default());
    let mut data = json!({ "userId": USER });
    data.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());

    subscriber(&queue, true)
        .handle(&message(event_type, &data))
        .await
        .unwrap();

    let record = only(&queue);
    assert_eq!(record["type"], format!("user.account.{code}"));
    assert_eq!(record["userId"], USER);
    assert_eq!(record["occurredAt"], "2027-01-01T00:00:00Z");
    assert_eq!(record["data"], json!({ "code": code }));
}

#[tokio::test]
async fn revoked_sessions_carry_their_reason_and_count() {
    let queue = Arc::new(Queue::default());
    let data = json!({ "userId": USER, "reason": "user_initiated", "revokedCount": 2 });

    subscriber(&queue, true)
        .handle(&message("user.all_sessions_revoked", &data))
        .await
        .unwrap();

    assert_eq!(
        only(&queue)["data"],
        json!({
            "code": "all_sessions_revoked",
            "params": { "reason": "user_initiated", "revokedCount": 2 }
        })
    );
}

#[rstest]
#[case("oauth.social_identity_linked", "social_identity_linked")]
#[case("oauth.social_identity_unlinked", "social_identity_unlinked")]
#[tokio::test]
async fn a_social_change_names_the_provider_only(#[case] event_type: &str, #[case] code: &str) {
    let queue = Arc::new(Queue::default());
    let data = json!({ "userId": USER, "provider": "github", "sessionId": "session" });

    subscriber(&queue, true)
        .handle(&message(event_type, &data))
        .await
        .unwrap();

    assert_eq!(
        only(&queue)["data"],
        json!({ "code": code, "params": { "provider": "github" } })
    );
}

#[rstest]
#[case("user.updated", json!({ "userId": USER, "fullNameChanged": false }))]
#[case("user.updated", json!({ "userId": USER }))]
#[case("user.all_sessions_revoked", json!({ "userId": USER, "reason": "user_initiated", "revokedCount": 0 }))]
#[case("user.all_sessions_revoked", json!({ "userId": USER, "reason": "password_change", "revokedCount": 3 }))]
#[case("user.all_sessions_revoked", json!({ "userId": USER }))]
#[case("oauth.social_identity_linked", json!({ "userId": USER }))]
#[case("email.change_requested", json!({ "userId": USER }))]
#[tokio::test]
async fn an_event_with_nothing_to_tell_queues_nothing(
    #[case] event_type: &str,
    #[case] data: Value,
) {
    let queue = Arc::new(Queue::default());

    subscriber(&queue, true)
        .handle(&message(event_type, &data))
        .await
        .unwrap();

    assert!(queue.queued.lock().unwrap().is_empty());
}

#[tokio::test]
async fn nothing_is_queued_while_the_flag_is_off() {
    let queue = Arc::new(Queue::default());

    subscriber(&queue, false)
        .handle(&message("password.changed", &json!({ "userId": USER })))
        .await
        .unwrap();

    assert!(queue.queued.lock().unwrap().is_empty());
}

#[rstest]
#[case(json!({}))]
#[case(json!({ "userId": "nobody" }))]
#[case(json!({ "userId": 7 }))]
#[tokio::test]
async fn an_event_without_a_valid_owner_is_a_permanent_failure(#[case] data: Value) {
    let queue = Arc::new(Queue::default());

    let outcome = subscriber(&queue, true)
        .handle(&message("password.changed", &data))
        .await;

    assert!(matches!(outcome, Err(HandlerError::Permanent(_))));
}

#[tokio::test]
async fn an_event_without_a_valid_time_is_a_permanent_failure() {
    let queue = Arc::new(Queue::default());
    let mut event = message("password.changed", &json!({ "userId": USER }));
    event.envelope["occurredAt"] = json!("yesterday");

    let outcome = subscriber(&queue, true).handle(&event).await;

    assert!(matches!(outcome, Err(HandlerError::Permanent(_))));
}

#[tokio::test]
async fn an_event_without_data_queues_nothing_when_it_has_nothing_to_tell() {
    let queue = Arc::new(Queue::default());
    let mut event = message("user.updated", &json!({}));
    event.envelope.as_object_mut().unwrap().remove("data");

    subscriber(&queue, true).handle(&event).await.unwrap();

    assert!(queue.queued.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_notification_the_envelope_refuses_is_a_permanent_failure() {
    let queue = Arc::new(Queue::default());
    let data = json!({ "userId": USER, "provider": "x".repeat(70_000) });

    let outcome = subscriber(&queue, true)
        .handle(&message("oauth.social_identity_linked", &data))
        .await;

    assert!(matches!(outcome, Err(HandlerError::Permanent(_))));
}

#[tokio::test]
async fn a_queue_that_fails_is_a_transient_failure() {
    let queue = Arc::new(Queue {
        failing: true,
        ..Queue::default()
    });

    let outcome = subscriber(&queue, true)
        .handle(&message("password.changed", &json!({ "userId": USER })))
        .await;

    assert!(matches!(outcome, Err(HandlerError::Transient(_))));
}
