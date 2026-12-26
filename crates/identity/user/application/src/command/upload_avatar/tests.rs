use crate::audit::doubles::assert_refused;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::command::sign_in::doubles::RecordedAudit;
use crate::command::two_factor::doubles::CLIENT;
use crate::step_up::doubles::{signed_in, signed_out};
use shared_domain::port::storage::{ObjectStore, StorageError, StoredObject};
use shared_domain::{Command as _, CommandHandler as _};
use test_support::id::SequenceUuidGenerator;
use test_support::log::LogRecorder;
use test_support::object_store::FakeObjectStore;
use test_support::users::{InMemoryUsers, record};
use tokio::sync::Semaphore;
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::avatar::{AvatarError, AvatarProcessingError, AvatarProcessor};
use user_domain::user::{
    AvatarKey, SavedUser, User, UserColumn, UserRepository, UserRepositoryError,
};

use super::{
    CONTENT_TYPE, UploadAvatar, UploadAvatarError, UploadAvatarHandler, UploadAvatarPorts,
};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";
const MISSING: &str = "8be90127-9840-4235-a6da-39b8debfb222";
const OLD_KEY: &str = "0123456789abcdef0123456789abcdef.webp";

/// What the double does with an upload.
#[derive(Debug, Clone, Copy)]
enum Behaviour {
    Encode,
    Reject,
    Fail,
    Die,
}

fn die() -> ! {
    panic!("the worker died")
}

#[derive(Debug)]
struct Processor(Behaviour);

impl AvatarProcessor for Processor {
    fn process(&self, contents: &[u8]) -> Result<Vec<u8>, AvatarProcessingError> {
        match self.0 {
            Behaviour::Encode => Ok([b"webp:".as_slice(), contents].concat()),
            Behaviour::Reject => Err(AvatarError::NotAccepted.into()),
            Behaviour::Fail => Err(AvatarProcessingError::EncodingFailed),
            Behaviour::Die => die(),
        }
    }
}

/// A repository whose writes fail.
#[derive(Debug)]
struct ReadOnly(InMemoryUsers);

#[async_trait::async_trait]
impl UserRepository for ReadOnly {
    async fn save(&self, _user: &User) -> Result<SavedUser, UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }
    async fn update_column(
        &self,
        _user: &User,
        _column: UserColumn<'_>,
    ) -> Result<(), UserRepositoryError> {
        Err(UserRepositoryError::Unavailable)
    }
    async fn delete(&self, user: &User) -> Result<(), UserRepositoryError> {
        self.0.delete(user).await
    }
    async fn find_by_id(&self, id: &str) -> Result<Option<User>, UserRepositoryError> {
        self.0.find_by_id(id).await
    }
    async fn find_by_email(&self, email: &str) -> Result<Option<User>, UserRepositoryError> {
        self.0.find_by_email(email).await
    }
    async fn find_by_email_case_insensitive(
        &self,
        email: &str,
    ) -> Result<Vec<User>, UserRepositoryError> {
        self.0.find_by_email_case_insensitive(email).await
    }
    async fn find_by_emails(&self, emails: &[String]) -> Result<Vec<User>, UserRepositoryError> {
        self.0.find_by_emails(emails).await
    }
}

fn users() -> Arc<InMemoryUsers> {
    let mut owner = record(OWNER, "owner@example.com");
    owner.avatar_key = Some(AvatarKey::parse(OLD_KEY).unwrap());
    Arc::new(
        InMemoryUsers::new()
            .with(owner)
            .with(record(OTHER, "other@example.com")),
    )
}

fn store_with_old() -> Arc<FakeObjectStore> {
    let store = Arc::new(FakeObjectStore::new());
    store
        .put_now(OLD_KEY, b"old".to_vec(), CONTENT_TYPE)
        .unwrap();
    store
}

fn handler(
    users: Arc<dyn UserRepository>,
    store: &Arc<FakeObjectStore>,
    behaviour: Behaviour,
) -> UploadAvatarHandler {
    UploadAvatarHandler::new(UploadAvatarPorts {
        audit: Arc::new(RecordedAudit::default()),
        users,
        processor: Arc::new(Processor(behaviour)),
        store: Arc::<FakeObjectStore>::clone(store),
        session: signed_in(),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        decodes: Arc::new(Semaphore::new(1)),
    })
}

fn owner() -> Principal {
    Principal::new(
        OWNER.to_owned(),
        Some("session".to_owned()),
        vec![ROLE_USER.to_owned()],
    )
}

fn command(
    id: &str,
    caller: Option<Principal>,
    upload: Result<Vec<u8>, AvatarError>,
) -> UploadAvatar {
    UploadAvatar {
        id: id.to_owned(),
        caller,
        upload,
        client_address: CLIENT.to_owned(),
    }
}

fn image() -> Vec<u8> {
    b"png".to_vec()
}

#[test]
fn the_command_has_its_bus_name() {
    assert_eq!(UploadAvatar::NAME, "UploadAvatar");
}

#[tokio::test]
async fn the_owner_stores_the_image_under_a_new_key_and_the_old_object_goes() {
    let users = users();
    let store = store_with_old();
    let handler = handler(
        Arc::<InMemoryUsers>::clone(&users),
        &store,
        Behaviour::Encode,
    );
    handler
        .handle(command(OWNER, Some(owner()), Ok(image())))
        .await
        .unwrap();
    let saved = users.find_by_id(OWNER).await.unwrap().unwrap();
    let key = saved.avatar_key().unwrap().as_str().to_owned();
    assert_ne!(key, OLD_KEY);
    assert_eq!(store.keys().unwrap(), vec![key.clone()]);
    let stored = store.get_now(&key).unwrap().unwrap();
    assert_eq!(stored.bytes, b"webp:png");
    assert_eq!(stored.content_type, "image/webp");
}

#[tokio::test]
async fn a_user_without_an_avatar_has_nothing_to_delete() {
    let users = Arc::new(InMemoryUsers::new().with(record(OWNER, "owner@example.com")));
    let store = Arc::new(FakeObjectStore::new());
    let handler = handler(
        Arc::<InMemoryUsers>::clone(&users),
        &store,
        Behaviour::Encode,
    );
    handler
        .handle(command(OWNER, Some(owner()), Ok(image())))
        .await
        .unwrap();
    assert_eq!(store.keys().unwrap().len(), 1);
}

#[tokio::test]
async fn a_store_that_cannot_put_fails_the_request_as_a_storage_error() {
    let users = users();
    let store = Arc::new(FakeObjectStore::failing());
    let handler = handler(
        Arc::<InMemoryUsers>::clone(&users),
        &store,
        Behaviour::Encode,
    );
    let outcome = handler
        .handle(command(OWNER, Some(owner()), Ok(image())))
        .await;
    assert!(matches!(outcome, Err(UploadAvatarError::Storage(_))));
}

#[tokio::test]
async fn the_old_object_stays_when_it_cannot_be_deleted_after_the_save() {
    // The put works, the delete of the old object fails: the request still succeeds.
    #[derive(Debug)]
    struct DeleteFails(FakeObjectStore);
    #[async_trait::async_trait]
    impl ObjectStore for DeleteFails {
        async fn put(
            &self,
            key: &str,
            bytes: Vec<u8>,
            content_type: &str,
        ) -> Result<(), StorageError> {
            self.0.put(key, bytes, content_type).await
        }
        async fn get(&self, key: &str) -> Result<Option<StoredObject>, StorageError> {
            self.0.get(key).await
        }
        async fn delete(&self, _key: &str) -> Result<(), StorageError> {
            Err(StorageError::new("delete failed"))
        }
    }
    let users = users();
    let store = Arc::new(DeleteFails(FakeObjectStore::new()));
    let handler = UploadAvatarHandler::new(UploadAvatarPorts {
        audit: Arc::new(RecordedAudit::default()),
        users: Arc::<InMemoryUsers>::clone(&users),
        processor: Arc::new(Processor(Behaviour::Encode)),
        store,
        session: signed_in(),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        decodes: Arc::new(Semaphore::new(1)),
    });
    let (log, _guard) = LogRecorder::install();
    handler
        .handle(command(OWNER, Some(owner()), Ok(image())))
        .await
        .unwrap();
    let saved = users.find_by_id(OWNER).await.unwrap().unwrap();
    assert_ne!(saved.avatar_key().unwrap().as_str(), OLD_KEY);
    let lines = log.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].field("avatar_key"), Some(OLD_KEY));
    assert_eq!(lines[0].field("operation"), Some("avatar.cleanup"));
}

#[tokio::test]
async fn a_failed_save_deletes_the_new_object_and_keeps_the_old_one() {
    let store = store_with_old();
    let handler = handler(
        Arc::new(ReadOnly(Arc::try_unwrap(users()).unwrap())),
        &store,
        Behaviour::Encode,
    );
    let outcome = handler
        .handle(command(OWNER, Some(owner()), Ok(image())))
        .await;
    assert!(matches!(outcome, Err(UploadAvatarError::Users(_))));
    assert_eq!(store.keys().unwrap(), vec![OLD_KEY.to_owned()]);
}

#[tokio::test]
async fn the_user_is_looked_up_before_the_access_rules_and_the_upload() {
    let store = store_with_old();
    let handler = handler(users(), &store, Behaviour::Encode);
    let missing = handler
        .handle(command(
            MISSING,
            Some(owner()),
            Err(AvatarError::MissingPart),
        ))
        .await;
    assert!(matches!(missing, Err(UploadAvatarError::NotFound)));
    let other = handler
        .handle(command(OTHER, Some(owner()), Err(AvatarError::MissingPart)))
        .await;
    assert!(matches!(other, Err(UploadAvatarError::Forbidden)));
    let anonymous = handler.handle(command(OWNER, None, Ok(image()))).await;
    assert!(matches!(anonymous, Err(UploadAvatarError::Forbidden)));
    assert_eq!(store.keys().unwrap(), vec![OLD_KEY.to_owned()]);
}

#[tokio::test]
async fn a_missing_part_is_the_message_of_the_php_service() {
    let store = Arc::new(FakeObjectStore::new());
    let handler = handler(users(), &store, Behaviour::Encode);
    let outcome = handler
        .handle(command(OWNER, Some(owner()), Err(AvatarError::MissingPart)))
        .await;
    assert!(matches!(
        outcome,
        Err(UploadAvatarError::Invalid(AvatarError::MissingPart))
    ));
    assert_eq!(store.keys().unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn an_image_that_breaks_a_rule_is_invalid_and_stores_nothing() {
    let store = Arc::new(FakeObjectStore::new());
    let handler = handler(users(), &store, Behaviour::Reject);
    let outcome = handler
        .handle(command(OWNER, Some(owner()), Ok(image())))
        .await;
    assert!(matches!(
        outcome,
        Err(UploadAvatarError::Invalid(AvatarError::NotAccepted))
    ));
    assert_eq!(store.keys().unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn an_encoder_that_fails_or_dies_is_an_encoding_failure() {
    for behaviour in [Behaviour::Fail, Behaviour::Die] {
        let store = Arc::new(FakeObjectStore::new());
        let handler = handler(users(), &store, behaviour);
        let outcome = handler
            .handle(command(OWNER, Some(owner()), Ok(image())))
            .await;
        assert!(matches!(outcome, Err(UploadAvatarError::EncodingFailed)));
        assert_eq!(store.keys().unwrap(), Vec::<String>::new());
    }
}

#[tokio::test]
async fn a_user_store_that_fails_while_reading_is_unavailable() {
    let store = Arc::new(FakeObjectStore::new());
    let handler = handler(
        Arc::new(InMemoryUsers::failing()),
        &store,
        Behaviour::Encode,
    );
    let outcome = handler
        .handle(command(OWNER, Some(owner()), Ok(image())))
        .await;
    assert!(matches!(outcome, Err(UploadAvatarError::Users(_))));
}

/// Counts how many images are decoded at once, and holds each for a while.
#[derive(Debug, Default)]
struct Overlap {
    running: AtomicUsize,
    most: AtomicUsize,
}

impl AvatarProcessor for Overlap {
    fn process(&self, contents: &[u8]) -> Result<Vec<u8>, AvatarProcessingError> {
        let now = self
            .running
            .fetch_add(1, Ordering::SeqCst)
            .saturating_add(1);
        self.most.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        self.running.fetch_sub(1, Ordering::SeqCst);
        Ok(contents.to_vec())
    }
}

/// The most images that were decoded at once when four uploads run together over `permits`.
async fn most_decoded_at_once(permits: usize) -> usize {
    let processor = Arc::new(Overlap::default());
    let handler = UploadAvatarHandler::new(UploadAvatarPorts {
        audit: Arc::new(RecordedAudit::default()),
        users: users(),
        processor: Arc::<Overlap>::clone(&processor),
        store: store_with_old(),
        session: signed_in(),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        decodes: Arc::new(Semaphore::new(permits)),
    });
    let uploads = (0..4).map(|_| handler.handle(command(OWNER, Some(owner()), Ok(image()))));

    for outcome in futures_util::future::join_all(uploads).await {
        outcome.unwrap();
    }

    processor.most.load(Ordering::SeqCst)
}

#[tokio::test]
async fn with_one_permit_two_uploads_never_decode_at_the_same_time() {
    assert_eq!(most_decoded_at_once(1).await, 1);
}

#[tokio::test]
async fn the_permits_set_how_many_uploads_decode_at_the_same_time() {
    assert_eq!(most_decoded_at_once(2).await, 2);
}

#[tokio::test]
async fn a_closed_semaphore_is_an_encoding_failure() {
    let store = store_with_old();
    let decodes = Arc::new(Semaphore::new(1));
    decodes.close();
    let handler = UploadAvatarHandler::new(UploadAvatarPorts {
        audit: Arc::new(RecordedAudit::default()),
        users: users(),
        processor: Arc::new(Processor(Behaviour::Encode)),
        store: Arc::<FakeObjectStore>::clone(&store),
        session: signed_in(),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        decodes,
    });

    let outcome = handler
        .handle(command(OWNER, Some(owner()), Ok(image())))
        .await;

    assert!(matches!(outcome, Err(UploadAvatarError::EncodingFailed)));
}

#[tokio::test]
async fn a_session_that_ended_or_cannot_be_read_stores_nothing() {
    for session_fails in [false, true] {
        let store = store_with_old();
        let handler = UploadAvatarHandler::new(UploadAvatarPorts {
            audit: Arc::new(RecordedAudit::default()),
            users: users(),
            processor: Arc::new(Processor(Behaviour::Encode)),
            store: Arc::<FakeObjectStore>::clone(&store),
            session: signed_out(session_fails),
            ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            decodes: Arc::new(Semaphore::new(1)),
        });

        let refused = handler
            .handle(command(OWNER, Some(owner()), Ok(image())))
            .await;

        assert_eq!(
            matches!(refused, Err(UploadAvatarError::Sessions(_))),
            session_fails
        );
        assert_eq!(
            matches!(refused, Err(UploadAvatarError::Unauthenticated)),
            !session_fails
        );
        assert_eq!(store.keys().unwrap(), vec![OLD_KEY.to_owned()]);
    }
}

#[tokio::test]
async fn a_refused_upload_is_audited() {
    let audit = Arc::new(RecordedAudit::default());
    let store = store_with_old();
    let handler = UploadAvatarHandler::new(UploadAvatarPorts {
        audit: Arc::<RecordedAudit>::clone(&audit),
        users: users(),
        processor: Arc::new(Processor(Behaviour::Encode)),
        store: Arc::<FakeObjectStore>::clone(&store),
        session: signed_in(),
        ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
        decodes: Arc::new(Semaphore::new(1)),
    });

    let refused = handler
        .handle(command(OTHER, Some(owner()), Ok(b"image".to_vec())))
        .await;

    assert!(refused.is_err());
    assert_refused(&audit, "forbidden");
}

/// Counts the images that were processed.
#[derive(Debug, Default)]
struct Counted(AtomicUsize);

impl AvatarProcessor for Counted {
    fn process(&self, contents: &[u8]) -> Result<Vec<u8>, AvatarProcessingError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(contents.to_vec())
    }
}

#[tokio::test]
async fn a_refused_caller_has_no_image_processed() {
    let processor = Arc::new(Counted::default());
    let cases = [
        (signed_in(), OWNER, None),
        (signed_in(), OTHER, Some(owner())),
        (signed_in(), MISSING, Some(owner())),
        (signed_out(false), OWNER, Some(owner())),
        (signed_out(true), OWNER, Some(owner())),
    ];
    for (session, id, caller) in cases {
        let handler = UploadAvatarHandler::new(UploadAvatarPorts {
            audit: Arc::new(RecordedAudit::default()),
            users: users(),
            processor: Arc::<Counted>::clone(&processor),
            store: store_with_old(),
            session,
            ids: Arc::new(SequenceUuidGenerator::starting_at(1)),
            decodes: Arc::new(Semaphore::new(1)),
        });

        let refused = handler.handle(command(id, caller, Ok(image()))).await;

        assert!(refused.is_err());
    }
    assert_eq!(processor.0.load(Ordering::SeqCst), 0);
}
