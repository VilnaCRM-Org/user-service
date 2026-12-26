use crate::audit::doubles::assert_refused;
use crate::command::sign_in::doubles::RecordedAudit;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use shared_domain::{CommandHandler as _, Uuid};
use test_support::clock::FakeClock;
use test_support::id::SequenceUuidGenerator;
use test_support::users::InMemoryUsers;
use user_domain::access_token::Principal;
use user_domain::social::{
    LinkGuard, SocialIdentity, SocialIdentityError, SocialIdentityRepository, SocialProvider,
    UnlinkedSocialIdentity,
};
use user_domain::user::UserRecord;

use super::{SocialUnlinkError, SocialUnlinkHandler, SocialUnlinkPorts, UnlinkSocialIdentity};
use crate::command::passkey_registration::doubles::MemoryCredentials;
use crate::command::passkey_sign_in::doubles::credential;
use crate::command::social_link::doubles::{RecordedEvents, events};
use crate::command::social_sign_in::doubles::MemoryIdentities;
use crate::command::social_sign_in::doubles::Overtaken;
use crate::command::two_factor::doubles::{
    CLIENT, ENCRYPTED, MemoryStore, USER_ID, caller, now, user_record,
};
use crate::step_up::StepUpError;
use crate::step_up::doubles::step_up;
use user_domain::passkey::PasskeyCredential;

/// What a concurrent request does to the links while an unlink runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Race {
    /// Another unlink removed the link between the check and the removal.
    LinkGone,
    /// The other unlink of the account removed its last link: the recount finds none.
    NoneLeft,
    /// The recount fails.
    RecountFails,
}

/// The links of a [`MemoryIdentities`], with the effect of a [`Race`].
#[derive(Debug)]
struct Racy {
    inner: Arc<MemoryIdentities>,
    race: Race,
    removed: AtomicBool,
    lookups: AtomicUsize,
}

#[async_trait]
impl SocialIdentityRepository for Racy {
    async fn link_if_unchanged(
        &self,
        identity: &SocialIdentity,
        forgotten: Option<&UnlinkedSocialIdentity>,
        guard: LinkGuard<'_>,
    ) -> Result<bool, SocialIdentityError> {
        self.inner
            .link_if_unchanged(identity, forgotten, guard)
            .await
    }

    async fn touch_last_used(
        &self,
        id: &str,
        at: std::time::SystemTime,
    ) -> Result<bool, SocialIdentityError> {
        self.inner.touch_last_used(id, at).await
    }

    async fn find_by_account(
        &self,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<Option<SocialIdentity>, SocialIdentityError> {
        self.inner.find_by_account(provider, provider_id).await
    }

    async fn find_by_user_and_provider(
        &self,
        user_id: &str,
        provider: SocialProvider,
    ) -> Result<Option<SocialIdentity>, SocialIdentityError> {
        let lookup = self.lookups.fetch_add(1, Ordering::SeqCst);
        if self.race == Race::LinkGone && lookup > 0 {
            return Ok(None);
        }
        self.inner
            .find_by_user_and_provider(user_id, provider)
            .await
    }

    async fn find_by_user(
        &self,
        user_id: &str,
    ) -> Result<Vec<SocialIdentity>, SocialIdentityError> {
        if self.removed.load(Ordering::SeqCst) {
            match self.race {
                Race::NoneLeft => return Ok(Vec::new()),
                Race::RecountFails => return Err(SocialIdentityError::Unavailable),
                Race::LinkGone => {}
            }
        }
        self.inner.find_by_user(user_id).await
    }

    async fn delete(&self, identity: &SocialIdentity) -> Result<(), SocialIdentityError> {
        SocialIdentityRepository::delete(self.inner.as_ref(), identity).await
    }

    async fn remove_and_record_unlink(
        &self,
        identity: &SocialIdentity,
        record: &UnlinkedSocialIdentity,
    ) -> Result<(), SocialIdentityError> {
        self.removed.store(true, Ordering::SeqCst);
        self.inner.remove_and_record_unlink(identity, record).await
    }
}

struct Rig {
    audit: Arc<RecordedAudit>,
    handler: SocialUnlinkHandler,
    identities: Arc<MemoryIdentities>,
    events: Arc<RecordedEvents>,
}

struct Parts {
    user: Option<UserRecord>,
    users_fail: bool,
    identities: MemoryIdentities,
    passkeys: MemoryCredentials,
    age: Option<Duration>,
    events: RecordedEvents,
    race: Option<Race>,
}

impl Parts {
    /// A user with a known password who linked github and google and signed in 10 s ago.
    fn new() -> Self {
        let identities = MemoryIdentities::default();
        identities.identities.lock().unwrap().extend([
            linked("identity-1", SocialProvider::Github, "gh-1"),
            linked("identity-2", SocialProvider::Google, "go-1"),
        ]);
        Self {
            user: Some(user_record(false, None)),
            users_fail: false,
            identities,
            passkeys: MemoryCredentials::default(),
            age: Some(Duration::from_secs(10)),
            events: RecordedEvents::default(),
            race: None,
        }
    }

    /// The same user without a known password.
    fn without_password(mut self) -> Self {
        self.user = self.user.map(|user| UserRecord {
            has_password: Some(false),
            ..user
        });
        self
    }

    /// The user registered a passkey.
    fn with_passkey(self) -> Self {
        let owned = PasskeyCredential {
            user_id: USER_ID.to_owned(),
            ..credential()
        };
        self.passkeys.rows.lock().unwrap().push(owned);
        self
    }

    /// Only github is linked.
    fn only_github(self) -> Self {
        self.identities
            .identities
            .lock()
            .unwrap()
            .retain(|identity| identity.provider == SocialProvider::Github);
        self
    }

    fn rig(self) -> Rig {
        let users = match (self.user, self.users_fail) {
            (_, true) => InMemoryUsers::failing(),
            (Some(user), false) => InMemoryUsers::new().with(user),
            (None, false) => InMemoryUsers::new(),
        };
        let identities = Arc::new(self.identities);
        let sink = Arc::new(self.events);
        let store: Arc<dyn SocialIdentityRepository> = match self.race {
            None => Arc::<MemoryIdentities>::clone(&identities),
            Some(race) => Arc::new(Racy {
                inner: Arc::<MemoryIdentities>::clone(&identities),
                race,
                removed: AtomicBool::new(false),
                lookups: AtomicUsize::new(0),
            }),
        };
        let audit = Arc::new(RecordedAudit::default());
        let handler = SocialUnlinkHandler::new(SocialUnlinkPorts {
            users: Arc::new(users),
            identities: store,
            passkeys: Arc::new(self.passkeys),
            step_up: step_up(self.age, MemoryStore::default(), false),
            events: events(Arc::<RecordedEvents>::clone(&sink)),
            audit: Arc::<RecordedAudit>::clone(&audit),
            clock: Arc::new(FakeClock::at(now())),
            ids: Arc::new(SequenceUuidGenerator::starting_at(800)),
        });
        Rig {
            audit,
            handler,
            identities,
            events: sink,
        }
    }
}

fn linked(id: &str, provider: SocialProvider, provider_id: &str) -> SocialIdentity {
    SocialIdentity::new(
        id.to_owned(),
        provider,
        provider_id.to_owned(),
        USER_ID.to_owned(),
        std::time::SystemTime::UNIX_EPOCH,
    )
}

fn command(provider: &str) -> UnlinkSocialIdentity {
    UnlinkSocialIdentity {
        caller: caller(),
        provider: provider.to_owned(),
        two_factor_code: None,
        client_address: CLIENT.to_owned(),
    }
}

#[tokio::test]
async fn an_unlink_removes_the_link_records_the_tombstone_and_publishes_the_event() {
    let rig = Parts::new().rig();

    rig.handler.handle(command("github")).await.unwrap();

    let remaining = rig.identities.identities.lock().unwrap().clone();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].provider, SocialProvider::Google);
    let tombstones = rig.identities.unlinks.lock().unwrap().clone();
    let [tombstone] = tombstones.as_slice() else {
        panic!("expected one tombstone");
    };
    assert_eq!(tombstone.provider_id, "gh-1");
    assert_eq!(tombstone.user_id, USER_ID);
    assert_eq!(tombstone.unlinked_at, now());
    assert_eq!(
        tombstone.id,
        Uuid::parse(&tombstone.id).unwrap().to_string()
    );
    assert_eq!(rig.events.types(), vec!["oauth.social_identity_unlinked"]);
}

#[tokio::test]
async fn the_provider_is_matched_in_any_case() {
    let rig = Parts::new().rig();

    rig.handler.handle(command("GitHub")).await.unwrap();

    assert_eq!(rig.identities.identities.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_provider_that_is_unknown_or_not_linked_is_not_linked() {
    for name in ["example", "google"] {
        let rig = Parts::new().only_github().rig();

        let error = rig.handler.handle(command(name)).await.unwrap_err();

        assert!(matches!(error, SocialUnlinkError::NotLinked), "{name}");
        assert_eq!(rig.events.types().len(), 0);
    }
}

#[tokio::test]
async fn the_only_way_to_sign_in_stays() {
    let rig = Parts::new().without_password().only_github().rig();

    let error = rig.handler.handle(command("github")).await.unwrap_err();

    assert!(matches!(error, SocialUnlinkError::LastSignInMethod));
    assert_eq!(rig.identities.identities.lock().unwrap().len(), 1);
    assert!(rig.identities.unlinks.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_known_password_is_another_way_to_sign_in() {
    let rig = Parts::new().only_github().rig();

    rig.handler.handle(command("github")).await.unwrap();

    assert!(rig.identities.identities.lock().unwrap().is_empty());
}

#[tokio::test]
async fn two_links_without_a_password_allow_one_unlink() {
    let rig = Parts::new().without_password().rig();

    rig.handler.handle(command("github")).await.unwrap();

    assert_eq!(rig.identities.identities.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_refused_unlink_spends_no_second_factor_code() {
    let mut parts = Parts::new().without_password().only_github();
    parts.user = parts.user.map(|user| UserRecord {
        two_factor_enabled: true,
        two_factor_secret: Some(ENCRYPTED.to_owned()),
        ..user
    });
    let rig = parts.rig();

    let error = rig.handler.handle(command("github")).await.unwrap_err();

    assert!(matches!(error, SocialUnlinkError::LastSignInMethod));
}

#[tokio::test]
async fn a_user_with_two_factor_needs_the_code() {
    let mut parts = Parts::new();
    parts.user = parts.user.map(|user| UserRecord {
        two_factor_enabled: true,
        two_factor_secret: Some(ENCRYPTED.to_owned()),
        ..user
    });
    let rig = parts.rig();

    let missing = rig.handler.handle(command("github")).await.unwrap_err();
    let ok = rig
        .handler
        .handle(UnlinkSocialIdentity {
            two_factor_code: Some("123456".to_owned()),
            ..command("github")
        })
        .await;

    assert!(matches!(
        missing,
        SocialUnlinkError::StepUp(StepUpError::CodeRequired)
    ));
    assert!(ok.is_ok());
}

#[tokio::test]
async fn a_token_without_a_session_or_a_user_that_is_gone_is_refused() {
    let anonymous = Principal::new(USER_ID.to_owned(), None, vec![]);
    let error = Parts::new()
        .rig()
        .handler
        .handle(UnlinkSocialIdentity {
            caller: anonymous,
            ..command("github")
        })
        .await
        .unwrap_err();
    assert!(matches!(error, SocialUnlinkError::SessionMissing));

    let mut parts = Parts::new();
    parts.user = None;
    let error = parts
        .rig()
        .handler
        .handle(command("github"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialUnlinkError::UserNotFound));
}

#[tokio::test]
async fn an_unlink_needs_a_recent_sign_in() {
    let mut parts = Parts::new();
    parts.age = Some(Duration::from_secs(4_000));

    let rig = parts.rig();

    let error = rig.handler.handle(command("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialUnlinkError::StepUp(StepUpError::ReauthenticationRequired)
    ));
    assert_refused(&rig.audit, "reauthentication_required");
}

#[tokio::test]
async fn the_failures_of_the_stores_and_of_the_outbox_are_passed_on() {
    let mut parts = Parts::new();
    parts.users_fail = true;
    let error = parts
        .rig()
        .handler
        .handle(command("github"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialUnlinkError::Users(_)));

    let mut parts = Parts::new();
    parts.identities.failing = true;
    let error = parts
        .rig()
        .handler
        .handle(command("github"))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        SocialUnlinkError::Identity(SocialIdentityError::Unavailable)
    ));

    let mut parts = Parts::new();
    parts.events.failing = true;
    let error = parts
        .rig()
        .handler
        .handle(command("github"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialUnlinkError::Events(_)));
}

#[tokio::test]
async fn a_conversion_of_the_other_refusals_keeps_them() {
    assert!(matches!(
        SocialUnlinkError::from(SocialIdentityError::NotFound),
        SocialUnlinkError::NotLinked
    ));
    for error in [
        SocialIdentityError::ProviderAlreadyLinked,
        SocialIdentityError::ProviderAccountAlreadyLinked,
        SocialIdentityError::Unavailable,
    ] {
        assert!(matches!(
            SocialUnlinkError::from(error),
            SocialUnlinkError::Identity(_)
        ));
    }
}

#[test]
fn the_debug_form_hides_the_code() {
    let printed = format!(
        "{:?}",
        UnlinkSocialIdentity {
            two_factor_code: Some("123456".to_owned()),
            ..command("github")
        }
    );

    assert!(printed.contains("github"));
    assert!(!printed.contains("123456"));
}

#[tokio::test]
async fn a_link_that_a_concurrent_unlink_removed_is_not_linked() {
    let mut parts = Parts::new();
    parts.race = Some(Race::LinkGone);
    let rig = parts.rig();

    let error = rig.handler.handle(command("github")).await.unwrap_err();

    assert!(matches!(error, SocialUnlinkError::NotLinked));
    assert_eq!(rig.events.types().len(), 0);
}

#[tokio::test]
async fn the_link_is_put_back_when_a_race_removed_the_last_other_one() {
    let mut parts = Parts::new().without_password();
    parts.race = Some(Race::NoneLeft);
    let rig = parts.rig();

    let error = rig.handler.handle(command("github")).await.unwrap_err();

    assert!(matches!(error, SocialUnlinkError::LastSignInMethod));
    assert_eq!(rig.identities.identities.lock().unwrap().len(), 2);
    assert!(rig.identities.unlinks.lock().unwrap().is_empty());
    assert_eq!(rig.events.types().len(), 0);
}

#[tokio::test]
async fn the_link_is_put_back_when_the_recount_fails() {
    let mut parts = Parts::new().without_password();
    parts.race = Some(Race::RecountFails);
    let rig = parts.rig();

    let error = rig.handler.handle(command("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialUnlinkError::Identity(SocialIdentityError::Unavailable)
    ));
    assert!(rig.identities.unlinks.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_registered_passkey_is_another_way_to_sign_in() {
    let rig = Parts::new()
        .without_password()
        .only_github()
        .with_passkey()
        .rig();

    rig.handler.handle(command("github")).await.unwrap();

    assert!(rig.identities.identities.lock().unwrap().is_empty());
    assert_eq!(rig.identities.unlinks.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_known_password_decides_without_reading_the_passkeys() {
    let mut parts = Parts::new().only_github();
    parts.passkeys.failing = true;
    let rig = parts.rig();

    rig.handler.handle(command("github")).await.unwrap();

    assert!(rig.identities.identities.lock().unwrap().is_empty());
}

#[tokio::test]
async fn neither_a_password_nor_a_passkey_leaves_the_last_link_in_place() {
    let rig = Parts::new().without_password().only_github().rig();

    let error = rig.handler.handle(command("github")).await.unwrap_err();

    assert!(matches!(error, SocialUnlinkError::LastSignInMethod));
}

#[tokio::test]
async fn a_failing_passkey_store_fails_the_unlink_and_keeps_the_link() {
    let mut parts = Parts::new().without_password().only_github();
    parts.passkeys.failing = true;
    let rig = parts.rig();

    let error = rig.handler.handle(command("github")).await.unwrap_err();

    assert!(matches!(error, SocialUnlinkError::Passkeys(_)));
    assert_eq!(rig.identities.identities.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_link_is_not_put_back_once_the_password_has_changed() {
    let mut parts = Parts::new().without_password();
    parts.race = Some(Race::NoneLeft);
    parts.identities.overtaken = Some(Overtaken::Account);
    let rig = parts.rig();

    rig.handler.handle(command("github")).await.unwrap();

    assert_eq!(rig.identities.unlinks.lock().unwrap().len(), 1);
    assert_eq!(rig.events.types().len(), 1);
}
