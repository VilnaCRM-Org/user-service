use std::sync::{Arc, Mutex};

use serde_json::json;
use shared_application::consumer::{HandlerError, MessageHandler as _};
use shared_domain::Uuid;
use user_domain::mail_records::{MailRecords, MailRecordsError};

use super::MailRecordsCleanup;
use crate::subscriber::testing::{USER, message};

#[derive(Debug, Default)]
struct Records {
    removed: Mutex<Vec<Uuid>>,
    failing: bool,
}

#[async_trait::async_trait]
impl MailRecords for Records {
    async fn remove_for_user(&self, user_id: Uuid) -> Result<u64, MailRecordsError> {
        if self.failing {
            return Err(MailRecordsError);
        }
        self.removed.lock().unwrap().push(user_id);
        Ok(1)
    }
}

#[test]
fn it_listens_to_the_deletion_of_a_user() {
    assert_eq!(MailRecordsCleanup::event_type(), "user.deleted");
}

#[tokio::test]
async fn the_records_of_the_deleted_user_are_removed() {
    let records = Arc::new(Records::default());

    MailRecordsCleanup::new(Arc::<Records>::clone(&records))
        .handle(&message("user.deleted", &json!({ "userId": USER })))
        .await
        .unwrap();

    assert_eq!(
        *records.removed.lock().unwrap(),
        vec![Uuid::parse(USER).unwrap()]
    );
}

#[tokio::test]
async fn an_event_without_a_valid_user_id_is_a_permanent_failure() {
    let records = Arc::new(Records::default());
    let subscriber = MailRecordsCleanup::new(Arc::<Records>::clone(&records));

    for data in [
        json!({}),
        json!({ "userId": "nobody" }),
        json!({ "userId": 7 }),
    ] {
        let outcome = subscriber.handle(&message("user.deleted", &data)).await;
        assert!(matches!(outcome, Err(HandlerError::Permanent(_))));
    }

    assert!(records.removed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_unavailable_store_is_a_transient_failure() {
    let records = Arc::new(Records {
        failing: true,
        ..Records::default()
    });

    let outcome = MailRecordsCleanup::new(records)
        .handle(&message("user.deleted", &json!({ "userId": USER })))
        .await;

    assert!(matches!(outcome, Err(HandlerError::Transient(_))));
}
