use std::net::IpAddr;
use std::time::Duration;

use shared_domain::{AuditKind, AuditSubject, Uuid};
use user_domain::social::{
    SocialFlowError, SocialIdentity, SocialIdentityError, SocialProvider, UnlinkedSocialIdentity,
};
use user_domain::user::UserRepository as _;

use super::doubles::{
    BINDING, CODE, EMAIL, FlowFault, Flows, Parts, STATE, USER_ID, callback, known_user, profile,
};
use super::{SocialDenial, SocialOutcome, SocialSignInError};
use crate::command::sign_in::SignedIn;
use crate::command::sign_in::doubles::{CountingLockout, Failing};
use crate::command::social_link::doubles::starting;
use crate::command::social_sign_in::doubles::Overtaken;
use crate::command::two_factor::doubles::{CLIENT, caller};

const SUBJECT: &str = "gh-1";

/// The sign-in that a callback ended with.
fn signed(outcome: SocialOutcome) -> SignedIn {
    match outcome {
        SocialOutcome::SignedIn(signed_in) => signed_in,
        SocialOutcome::Link(result) => panic!("a link flow ended with {result}"),
    }
}

/// The address that every audit line of [`callback`] names.
fn client_ip() -> IpAddr {
    CLIENT.parse().unwrap()
}

fn github(email: &str, verified: bool) -> Parts {
    Parts::github(profile(SUBJECT, email, verified))
}

fn stored_identity(user_id: &str) -> SocialIdentity {
    SocialIdentity::new(
        "identity-1".to_owned(),
        SocialProvider::Github,
        SUBJECT.to_owned(),
        user_id.to_owned(),
        std::time::SystemTime::UNIX_EPOCH,
    )
}

fn with_known_user(mut parts: Parts) -> Parts {
    parts.users = parts.users.with(known_user());
    parts
}

#[tokio::test]
async fn start_stores_a_sign_in_flow_and_returns_where_to_go() {
    let rig = github(EMAIL, true).rig();

    let started = rig
        .handler
        .start("github", "https://api.test/cb")
        .await
        .unwrap();

    assert_eq!(started.state, STATE);
    assert_eq!(started.flow_binding_token, BINDING);
    let requests = rig.flows.started.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].provider, "github");
    assert_eq!(requests[0].redirect_uri, "https://api.test/cb");
    assert_eq!(requests[0].link, None);
}

#[tokio::test]
async fn start_passes_the_refusal_of_the_flow_on() {
    let mut parts = github(EMAIL, true);
    parts.flows.fault = FlowFault::Start(SocialFlowError::UnsupportedProvider);
    let rig = parts.rig();

    let error = rig.handler.start("example", "uri").await.unwrap_err();

    assert_eq!(error, SocialFlowError::UnsupportedProvider);
}

#[tokio::test]
async fn a_new_verified_address_creates_a_confirmed_account_without_a_known_password() {
    let rig = github("New.User@Example.com", true).rig();

    let signed_in = signed(rig.handler.callback(&callback("github")).await.unwrap());

    let SignedIn::Tokens(tokens) = signed_in else {
        panic!("expected tokens");
    };
    assert_eq!(tokens.refresh_token, "token-32");
    let users = rig
        .users
        .find_by_email_case_insensitive("new.user@example.com")
        .await
        .unwrap();
    let [user] = users.as_slice() else {
        panic!("expected one user");
    };
    assert!(user.is_confirmed());
    assert!(!user.has_password());
    assert_eq!(user.password_hash(), "plain:token-32");
    assert_eq!(user.email(), "New.User@Example.com");
    assert_eq!(user.initials(), "Ja");
    let identities = rig.identities.identities.lock().unwrap().clone();
    let [identity] = identities.as_slice() else {
        panic!("expected one link");
    };
    assert_eq!(identity.provider_id, SUBJECT);
    assert_eq!(identity.user_id, user.id().to_string());
    assert_eq!(
        rig.provider.exchanged.lock().unwrap().clone(),
        vec![(CODE.to_owned(), "verifier-1".to_owned())]
    );
    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, AuditKind::SigninSuccess);
    assert!(matches!(events[0].subject, AuditSubject::User(_)));
    assert_eq!(events[0].client_ip, Some(client_ip()));
}

#[tokio::test]
async fn the_initials_come_from_the_address_when_the_provider_has_no_name() {
    let mut parts = github("zed@example.com", true);
    parts.profile = Ok(user_domain::social::SocialProfile {
        name: "  ".to_owned(),
        ..profile(SUBJECT, "zed@example.com", true)
    });
    let rig = parts.rig();

    rig.handler.callback(&callback("github")).await.unwrap();

    let users = rig
        .users
        .find_by_email_case_insensitive("zed@example.com")
        .await
        .unwrap();
    assert_eq!(users[0].initials(), "ze");
}

#[tokio::test]
async fn a_confirmed_account_with_the_address_is_linked_and_signed_in() {
    let rig = with_known_user(github("KNOWN@example.com", true)).rig();

    let signed_in = signed(rig.handler.callback(&callback("github")).await.unwrap());

    assert!(matches!(signed_in, SignedIn::Tokens(_)));
    let identities = rig.identities.identities.lock().unwrap().clone();
    assert_eq!(identities[0].user_id, USER_ID);
    assert_eq!(rig.sessions.sessions.lock().unwrap()[0].user_id, USER_ID);
}

#[tokio::test]
async fn an_account_that_changed_before_the_link_was_stored_gets_no_link_and_no_session() {
    let mut parts = with_known_user(github(EMAIL, true));
    parts.identities.overtaken = Some(Overtaken::Account);
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::LinkRefused), "{error:?}");
    assert!(rig.identities.identities.lock().unwrap().is_empty());
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_unconfirmed_account_is_never_linked_or_confirmed() {
    let mut parts = github(EMAIL, true);
    parts.users = parts.users.with(user_domain::user::UserRecord {
        confirmed: false,
        ..known_user()
    });
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::UnconfirmedAccountLink));
    assert!(rig.identities.identities.lock().unwrap().is_empty());
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert!(!stored.is_confirmed());
}

#[tokio::test]
async fn several_accounts_with_the_address_block_the_link() {
    let mut parts = github(EMAIL, true);
    parts.users = parts
        .users
        .with(known_user())
        .with(test_support::users::record(
            "018dd6ba-e901-7a8c-b27d-65d122caca6c",
            "KNOWN@example.com",
        ));
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::DuplicateEmail));
}

#[tokio::test]
async fn an_unverified_address_creates_and_links_nothing() {
    let rig = with_known_user(github(EMAIL, false)).rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::Flow(SocialFlowError::UnverifiedProviderEmail)
    ));
    assert!(rig.identities.identities.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_linked_account_signs_in_without_a_verified_address_and_records_its_use() {
    let parts = with_known_user(github("other@example.com", false));
    parts
        .identities
        .identities
        .lock()
        .unwrap()
        .push(stored_identity(USER_ID));
    let rig = parts.rig();

    let signed_in = signed(rig.handler.callback(&callback("github")).await.unwrap());

    assert!(matches!(signed_in, SignedIn::Tokens(_)));
    let identities = rig.identities.identities.lock().unwrap().clone();
    assert_eq!(identities.len(), 1);
    assert_ne!(identities[0].last_used_at, identities[0].created_at);
}

fn linked_known_user(lockout: CountingLockout) -> Parts {
    let mut parts = with_known_user(github("other@example.com", false));
    parts.lockout = lockout;
    parts
        .identities
        .identities
        .lock()
        .unwrap()
        .push(stored_identity(USER_ID));
    parts
}

#[rstest::rstest]
#[case::the_link_is_removed(true, None)]
#[case::the_credentials_change(false, Some(Failing::PasswordChanged))]
#[tokio::test]
async fn a_sign_in_that_a_change_of_the_account_overtakes_opens_no_session(
    #[case] removed_before_touch: bool,
    #[case] failing: Option<Failing>,
) {
    let mut parts = linked_known_user(CountingLockout::new(5));
    parts.identities.overtaken = removed_before_touch.then_some(Overtaken::LinkRemoved);
    parts.sessions.failing = failing;
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(
        matches!(error, SocialSignInError::AccountChanged),
        "{error:?}"
    );
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_linked_identity_of_a_locked_account_gets_no_session() {
    let rig = linked_known_user(CountingLockout::new(0)).rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::Locked { retry_after } if retry_after == Duration::from_mins(15)
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    assert!(rig.sessions.pending.lock().unwrap().is_empty());
    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, AuditKind::Lockout);
    assert_eq!(
        events[0].subject,
        AuditSubject::User(Uuid::parse(USER_ID).unwrap())
    );
    assert_eq!(events[0].client_ip, Some(client_ip()));
}

#[rstest::rstest]
#[case(Some(Duration::from_mins(7)), Duration::from_mins(7))]
// A store that cannot say how long the lock stands answers with the whole duration.
#[case(None, Duration::from_mins(15))]
#[tokio::test]
async fn the_refusal_of_a_locked_account_says_how_long_the_lock_has_left(
    #[case] remaining: Option<Duration>,
    #[case] expected: Duration,
) {
    let rig = linked_known_user(CountingLockout {
        remaining,
        ..CountingLockout::new(0)
    })
    .rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::Locked { retry_after } if retry_after == expected
    ));
}

#[tokio::test]
async fn a_locked_account_with_two_factor_gets_no_pending_step() {
    let mut parts = linked_known_user(CountingLockout::new(0));
    parts.users = parts.users.with(user_domain::user::UserRecord {
        two_factor_enabled: true,
        ..known_user()
    });
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::Locked { .. }));
    assert!(rig.sessions.pending.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_locked_address_gets_no_new_account_and_no_link() {
    let mut parts = github("New.User@Example.com", true);
    parts.lockout = CountingLockout::new(0);
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::Locked { .. }));
    assert!(rig.identities.identities.lock().unwrap().is_empty());
    assert!(
        rig.users
            .find_by_email_case_insensitive("new.user@example.com")
            .await
            .unwrap()
            .is_empty()
    );
    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, AuditKind::Lockout);
    assert_eq!(events[0].subject, AuditSubject::Anonymous);
    assert_eq!(events[0].client_ip, Some(client_ip()));
}

#[tokio::test]
async fn a_locked_account_with_the_address_is_not_linked_automatically() {
    let mut parts = with_known_user(github("KNOWN@example.com", true));
    parts.lockout = CountingLockout::new(0);
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::Locked { .. }));
    assert!(rig.identities.identities.lock().unwrap().is_empty());
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    let events = rig.audit.events();
    assert_eq!(
        events[0].subject,
        AuditSubject::User(Uuid::parse(USER_ID).unwrap())
    );
}

#[tokio::test]
async fn a_locked_address_of_several_accounts_is_refused_without_a_subject() {
    let mut parts = github(EMAIL, true);
    parts.lockout = CountingLockout::new(0);
    parts.users = parts
        .users
        .with(known_user())
        .with(test_support::users::record(
            "018dd6ba-e901-7a8c-b27d-65d122caca6c",
            "KNOWN@example.com",
        ));
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::Locked { .. }));
    assert_eq!(rig.audit.events()[0].subject, AuditSubject::Anonymous);
}

#[tokio::test]
async fn a_lockout_store_that_cannot_answer_stops_a_verified_address_before_it_resolves() {
    let mut parts = github("New.User@Example.com", true);
    parts.lockout = CountingLockout {
        failing: true,
        ..CountingLockout::new(3)
    };
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::LockoutUnavailable { .. }
    ));
    assert!(rig.identities.identities.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_lockout_store_that_cannot_answer_opens_no_session() {
    let rig = linked_known_user(CountingLockout {
        failing: true,
        ..CountingLockout::new(3)
    })
    .rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::LockoutUnavailable { .. }
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_link_to_a_missing_user_is_refused() {
    let parts = github(EMAIL, true);
    parts
        .identities
        .identities
        .lock()
        .unwrap()
        .push(stored_identity(USER_ID));
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::UserNotFound));
}

#[tokio::test]
async fn an_unlinked_provider_account_is_not_attached_again() {
    let parts = with_known_user(github(EMAIL, true));
    parts
        .identities
        .unlinks
        .lock()
        .unwrap()
        .push(UnlinkedSocialIdentity {
            id: "unlink-1".to_owned(),
            provider: SocialProvider::Github,
            provider_id: SUBJECT.to_owned(),
            user_id: USER_ID.to_owned(),
            unlinked_at: std::time::SystemTime::UNIX_EPOCH,
        });
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::SocialIdentityUnlinked));
    assert!(rig.identities.identities.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_user_with_two_factor_gets_a_pending_step_and_no_session() {
    let mut parts = github(EMAIL, true);
    parts.users = parts.users.with(user_domain::user::UserRecord {
        two_factor_enabled: true,
        ..known_user()
    });
    let rig = parts.rig();

    let signed_in = signed(rig.handler.callback(&callback("github")).await.unwrap());

    let SignedIn::TwoFactorPending { pending_session_id } = signed_in else {
        panic!("expected a pending step");
    };
    let pending = rig.sessions.pending.lock().unwrap().clone();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, pending_session_id);
    assert_eq!(pending[0].user_id, USER_ID);
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_replayed_state_is_refused_before_the_provider_is_called() {
    let rig = github(EMAIL, true).rig();
    rig.handler.callback(&callback("github")).await.unwrap();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::Flow(SocialFlowError::InvalidState)
    ));
    assert_eq!(rig.provider.exchanged.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_state_of_another_provider_is_refused() {
    let mut parts = github(EMAIL, true);
    parts.flows = Flows::of(SocialProvider::Google, false);
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::Flow(SocialFlowError::ProviderMismatch)
    ));
}

#[tokio::test]
async fn a_link_flow_links_the_user_of_the_state_and_opens_no_session() {
    let mut parts = github(EMAIL, true);
    parts.flows = Flows::of(SocialProvider::Github, true);
    parts.users = parts.users.with(known_user());
    let rig = parts.rig();

    let outcome = rig.handler.callback(&callback("github")).await.unwrap();

    assert!(matches!(outcome, SocialOutcome::Link("linked")));
    assert_eq!(rig.identities.identities.lock().unwrap().len(), 1);
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn a_link_flow_that_fails_without_a_result_code_is_an_error() {
    let mut parts = github(EMAIL, true);
    parts.flows = Flows::of(SocialProvider::Github, true);
    parts.users = parts.users.with(known_user());
    parts.identities.failing = true;
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(error, SocialSignInError::Link(_)));
}

#[tokio::test]
async fn a_refusal_of_the_consent_screen_ends_a_link_flow_as_cancelled() {
    let mut parts = github(EMAIL, true);
    parts.flows = Flows::of(SocialProvider::Github, true);
    let rig = parts.rig();
    let denial = SocialDenial {
        provider: "github".to_owned(),
        state: STATE.to_owned(),
        flow_binding: BINDING.to_owned(),
    };

    let result = rig.handler.deny(&denial).await.unwrap();

    assert_eq!(result, "cancelled");
    assert!(rig.provider.exchanged.lock().unwrap().is_empty());
    assert!(rig.identities.identities.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_signed_in_user_starts_a_link_through_the_handler() {
    let mut parts = github(EMAIL, true);
    parts.users = parts.users.with(known_user());
    let rig = parts.rig();
    let caller = caller();

    let started = rig
        .handler
        .start_link(&caller, &starting("github", None))
        .await
        .unwrap();

    assert_eq!(started.state, STATE);
    let requests = rig.flows.started.lock().unwrap().clone();
    assert_eq!(requests[0].link.as_ref().unwrap().user_id, USER_ID);
}

#[tokio::test]
async fn a_provider_that_is_not_switched_on_is_unsupported() {
    let mut parts = github(EMAIL, true);
    parts.flows = Flows::of(SocialProvider::Google, false);
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("google")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::Flow(SocialFlowError::UnsupportedProvider)
    ));
}

#[tokio::test]
async fn the_failures_of_the_provider_stop_the_sign_in() {
    let mut parts = github(EMAIL, true);
    parts.exchange = Err(SocialFlowError::ProviderUnavailable);
    let rig = parts.rig();
    let exchange = rig.handler.callback(&callback("github")).await.unwrap_err();
    assert!(matches!(
        exchange,
        SocialSignInError::Flow(SocialFlowError::ProviderUnavailable)
    ));

    let mut parts = github(EMAIL, true);
    parts.profile = Err(SocialFlowError::EmailUnavailable);
    let rig = parts.rig();
    let profile = rig.handler.callback(&callback("github")).await.unwrap_err();
    assert!(matches!(
        profile,
        SocialSignInError::Flow(SocialFlowError::EmailUnavailable)
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_store_that_fails_stops_the_sign_in() {
    let mut parts = github(EMAIL, true);
    parts.identities.failing = true;
    let error = parts
        .rig()
        .handler
        .callback(&callback("github"))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        SocialSignInError::Identity(SocialIdentityError::Unavailable)
    ));

    let mut parts = github(EMAIL, true);
    parts.users = test_support::users::InMemoryUsers::failing();
    let error = parts
        .rig()
        .handler
        .callback(&callback("github"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialSignInError::Users(_)));

    let mut parts = github(EMAIL, true);
    parts.hasher.failing = true;
    let error = parts
        .rig()
        .handler
        .callback(&callback("github"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialSignInError::Hashing(_)));

    let mut parts = github(EMAIL, true);
    parts.sessions.failing = Some(Failing::Sessions);
    let error = parts
        .rig()
        .handler
        .callback(&callback("github"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialSignInError::Session(_)));

    let mut parts = with_known_user(github(EMAIL, true));
    parts.users = parts.users.with(user_domain::user::UserRecord {
        two_factor_enabled: true,
        ..known_user()
    });
    parts.sessions.failing = Some(Failing::Pending);
    let error = parts
        .rig()
        .handler
        .callback(&callback("github"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialSignInError::Session(_)));
}

#[tokio::test]
async fn a_link_that_loses_a_race_keeps_its_refusal() {
    let mut parts = with_known_user(github(EMAIL, true));
    parts.identities.insert_refused = Some(SocialIdentityError::ProviderAccountAlreadyLinked);
    let error = parts
        .rig()
        .handler
        .callback(&callback("github"))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        SocialSignInError::Identity(SocialIdentityError::ProviderAccountAlreadyLinked)
    ));
}

#[test]
fn an_address_taken_in_the_meantime_is_a_duplicate() {
    let error: SocialSignInError = user_domain::user::UserRepositoryError::DuplicateEmail {
        email: "race@example.com".to_owned(),
    }
    .into();

    assert!(matches!(error, SocialSignInError::DuplicateEmail));
}

#[tokio::test]
async fn a_refusal_of_the_consent_screen_consumes_the_state_and_asks_for_the_parameters() {
    let rig = github(EMAIL, true).rig();
    let denial = SocialDenial {
        provider: "github".to_owned(),
        state: STATE.to_owned(),
        flow_binding: BINDING.to_owned(),
    };

    let error = rig.handler.deny(&denial).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::Flow(SocialFlowError::MissingParameters)
    ));
    assert_eq!(rig.flows.consumed.lock().unwrap().len(), 1);
    let again = rig.handler.deny(&denial).await.unwrap_err();
    assert!(matches!(
        again,
        SocialSignInError::Flow(SocialFlowError::InvalidState)
    ));
}

#[test]
fn debug_output_names_no_code_state_or_binding() {
    let callback = callback("github");
    let text = format!("{callback:?}");
    assert!(!text.contains(CODE) && !text.contains(STATE) && !text.contains(BINDING));
    let denial = SocialDenial {
        provider: "github".to_owned(),
        state: STATE.to_owned(),
        flow_binding: BINDING.to_owned(),
    };
    let text = format!("{denial:?}");
    assert!(!text.contains(STATE) && !text.contains(BINDING));
}

#[tokio::test]
async fn a_state_store_that_is_down_fails_the_callback_closed() {
    let mut parts = github(EMAIL, true);
    parts.flows.fault = FlowFault::Consume(SocialFlowError::StateStoreUnavailable {
        retry_after: Duration::from_secs(1),
    });
    let rig = parts.rig();

    let error = rig.handler.callback(&callback("github")).await.unwrap_err();

    assert!(matches!(
        error,
        SocialSignInError::Flow(SocialFlowError::StateStoreUnavailable { .. })
    ));
    assert!(rig.provider.exchanged.lock().unwrap().is_empty());
}

#[test]
fn the_initials_are_two_characters_of_the_trimmed_name_or_the_address() {
    use super::resolve::initials;

    assert_eq!(initials("  Éléonore  ", "a@example.com"), "Él");
    assert_eq!(initials("", "bob@example.com"), "bo");
    assert_eq!(initials("   ", "bob@example.com"), "bo");
    assert_eq!(initials("", "no-separator"), "no");
    assert_eq!(initials("X", "x@example.com"), "X");
}

#[tokio::test]
async fn a_client_without_an_address_is_audited_without_one() {
    let rig = with_known_user(github("KNOWN@example.com", true)).rig();
    let mut request = callback("github");
    request.client.ip_address = "not an address".to_owned();

    let signed_in = rig.handler.callback(&request).await.unwrap();

    assert!(matches!(
        signed_in,
        SocialOutcome::SignedIn(SignedIn::Tokens(_))
    ));
    let events = rig.audit.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].client_ip, None);
}

#[tokio::test]
async fn the_doubles_answer_the_operations_that_the_sign_in_never_uses() {
    use super::doubles::MemoryIdentities;

    test_support::exercise::social_identities(&MemoryIdentities::default()).await;
    test_support::exercise::social_unlinks(&MemoryIdentities::default()).await;
    let rig = github("a@b.c", true).rig();
    test_support::exercise::social_provider(rig.provider.as_ref()).await;
}

#[tokio::test]
async fn a_link_that_finds_an_unlink_when_it_is_stored_opens_no_session() {
    let mut parts = with_known_user(github(EMAIL, true));
    parts.identities.insert_refused = Some(SocialIdentityError::Unlinked);
    let rig = parts.rig();

    let refused = rig.handler.callback(&callback("github")).await;

    assert!(matches!(
        refused,
        Err(SocialSignInError::SocialIdentityUnlinked)
    ));
    assert!(rig.sessions.sessions.lock().unwrap().is_empty());
}
