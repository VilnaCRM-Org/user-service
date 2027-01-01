use std::time::Duration;

use crate::audit::doubles::assert_refused;
use test_support::users::InMemoryUsers;
use user_domain::session::Session;
use user_domain::social::{
    LinkContext, SocialFlowError, SocialIdentity, SocialIdentityError, SocialProvider,
    UnlinkedSocialIdentity,
};
use user_domain::user::UserRecord;

use super::doubles::{PROVIDER_ID, Parts, completing, starting};
use super::{RESULT_LINKED, SocialLinkError};
use crate::command::social_sign_in::doubles::{FlowFault, Overtaken};
use crate::command::two_factor::doubles::{
    FoundSession, MemoryStore, SESSION_ID, USER_ID, caller, now, session_aged, user_record,
};
use crate::step_up::StepUpError;
use crate::step_up::doubles::step_up;

const OTHER_USER: &str = "018dd6ba-e901-7a8c-b27d-65d122caca6c";

fn context() -> LinkContext {
    LinkContext {
        user_id: USER_ID.to_owned(),
        session_id: SESSION_ID.to_owned(),
    }
}

fn identity(user_id: &str, provider_id: &str) -> SocialIdentity {
    SocialIdentity::new(
        "identity-1".to_owned(),
        SocialProvider::Github,
        provider_id.to_owned(),
        user_id.to_owned(),
        std::time::SystemTime::UNIX_EPOCH,
    )
}

fn with_identity(parts: Parts, identity: SocialIdentity) -> Parts {
    parts.identities.identities.lock().unwrap().push(identity);
    parts
}

fn with_session(mut parts: Parts, session: Option<Session>) -> Parts {
    parts.session = FoundSession {
        session,
        failing: false,
    };
    parts
}

#[tokio::test]
async fn start_records_the_user_and_the_session_in_the_state() {
    let rig = Parts::github().rig();

    let started = rig
        .handler
        .start(&caller(), &starting("github", None))
        .await
        .unwrap();

    assert_eq!(started.authorization_url, "https://provider.test/github");
    let requests = rig.flows.started.lock().unwrap().clone();
    let [request] = requests.as_slice() else {
        panic!("expected one flow");
    };
    assert_eq!(request.provider, "github");
    assert_eq!(request.redirect_uri, "https://api.test/cb");
    assert_eq!(request.link, Some(context()));
}

#[tokio::test]
async fn start_with_a_valid_second_factor_code_succeeds() {
    let rig = Parts::github().with_two_factor().rig();

    let started = rig
        .handler
        .start(&caller(), &starting("github", Some("123456")))
        .await;

    assert!(started.is_ok());
}

#[tokio::test]
async fn start_needs_the_second_factor_code_of_a_user_who_has_one() {
    let rig = Parts::github().with_two_factor().rig();

    let missing = rig
        .handler
        .start(&caller(), &starting("github", None))
        .await
        .unwrap_err();
    let wrong = rig
        .handler
        .start(&caller(), &starting("github", Some("000000")))
        .await
        .unwrap_err();

    assert!(matches!(
        missing,
        SocialLinkError::StepUp(StepUpError::CodeRequired)
    ));
    assert!(matches!(
        wrong,
        SocialLinkError::StepUp(StepUpError::CodeInvalid)
    ));
    assert!(rig.flows.started.lock().unwrap().is_empty());
}

#[tokio::test]
async fn start_without_a_session_in_the_token_is_refused() {
    let rig = Parts::github().rig();
    let anonymous = user_domain::access_token::Principal::new(USER_ID.to_owned(), None, vec![]);

    let error = rig
        .handler
        .start(&anonymous, &starting("github", None))
        .await
        .unwrap_err();

    assert!(matches!(error, SocialLinkError::SessionMissing));
    assert_refused(&rig.audit, "unauthenticated");
}

#[tokio::test]
async fn start_for_a_user_that_is_gone_is_refused() {
    let mut parts = Parts::github();
    parts.users = InMemoryUsers::new();

    let error = parts
        .rig()
        .handler
        .start(&caller(), &starting("github", None))
        .await
        .unwrap_err();

    assert!(matches!(error, SocialLinkError::UserNotFound));
}

fn unconfirmed(mut parts: Parts) -> Parts {
    parts.users = InMemoryUsers::new().with(UserRecord {
        confirmed: false,
        ..user_record(false, None)
    });
    parts
}

#[tokio::test]
async fn start_refuses_an_unconfirmed_account_and_stores_no_state() {
    let rig = unconfirmed(Parts::github()).rig();

    let error = rig
        .handler
        .start(&caller(), &starting("github", None))
        .await
        .unwrap_err();

    assert!(matches!(error, SocialLinkError::AccountUnconfirmed));
    assert!(rig.flows.started.lock().unwrap().is_empty());
}

#[tokio::test]
async fn complete_refuses_an_account_that_is_not_confirmed() {
    let rig = unconfirmed(Parts::github()).rig();

    let result = rig
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap();

    assert_eq!(result, "account_unconfirmed");
    assert!(rig.identities.identities.lock().unwrap().is_empty());
    assert_eq!(rig.events.types().len(), 0);
}

#[tokio::test]
async fn start_needs_a_recent_sign_in() {
    let mut parts = Parts::github();
    parts.step_up = step_up(
        Some(Duration::from_secs(4_000)),
        MemoryStore::default(),
        false,
    );

    let error = parts
        .rig()
        .handler
        .start(&caller(), &starting("github", None))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SocialLinkError::StepUp(StepUpError::ReauthenticationRequired)
    ));
}

#[tokio::test]
async fn start_refuses_a_provider_that_is_not_switched_on() {
    let rig = Parts::github().rig();

    let error = rig
        .handler
        .start(&caller(), &starting("example", None))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SocialLinkError::Flow(SocialFlowError::UnsupportedProvider)
    ));
}

#[tokio::test]
async fn start_refuses_a_provider_that_is_linked_before_the_second_factor_is_asked() {
    let parts = with_identity(Parts::github().with_two_factor(), identity(USER_ID, "gh-9"));

    let error = parts
        .rig()
        .handler
        .start(&caller(), &starting("github", None))
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        SocialLinkError::Identity(SocialIdentityError::ProviderAlreadyLinked)
    ));
}

#[tokio::test]
async fn start_passes_the_failures_of_the_stores_and_the_flow_on() {
    let mut parts = Parts::github();
    parts.users = InMemoryUsers::failing();
    let error = parts
        .rig()
        .handler
        .start(&caller(), &starting("github", None))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialLinkError::Users(_)));

    let mut parts = Parts::github();
    parts.identities.failing = true;
    let error = parts
        .rig()
        .handler
        .start(&caller(), &starting("github", None))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        SocialLinkError::Identity(SocialIdentityError::Unavailable)
    ));

    let mut parts = Parts::github();
    parts.flows.fault = FlowFault::Start(SocialFlowError::ProviderUnavailable);
    let error = parts
        .rig()
        .handler
        .start(&caller(), &starting("github", None))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        SocialLinkError::Flow(SocialFlowError::ProviderUnavailable)
    ));
}

#[tokio::test]
async fn complete_links_the_account_and_publishes_the_event() {
    let rig = Parts::github().rig();

    let result = rig
        .handler
        .complete(&context(), &completing("github", "verifier-1"))
        .await
        .unwrap();

    assert_eq!(result, RESULT_LINKED);
    let identities = rig.identities.identities.lock().unwrap().clone();
    let [linked] = identities.as_slice() else {
        panic!("expected one link");
    };
    assert_eq!(linked.user_id, USER_ID);
    assert_eq!(linked.provider_id, PROVIDER_ID);
    assert_eq!(linked.provider, SocialProvider::Github);
    assert_eq!(linked.created_at, now());
    assert_eq!(
        rig.provider.exchanged.lock().unwrap().clone(),
        vec![("code-1".to_owned(), "verifier-1".to_owned())]
    );
    assert_eq!(rig.events.types(), vec!["oauth.social_identity_linked"]);
}

#[tokio::test]
async fn complete_forgets_the_record_of_an_earlier_unlink_of_the_account() {
    let parts = Parts::github();
    parts
        .identities
        .unlinks
        .lock()
        .unwrap()
        .push(UnlinkedSocialIdentity {
            id: "unlink-1".to_owned(),
            provider: SocialProvider::Github,
            provider_id: PROVIDER_ID.to_owned(),
            user_id: USER_ID.to_owned(),
            unlinked_at: std::time::SystemTime::UNIX_EPOCH,
        });
    let rig = parts.rig();

    let result = rig
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap();

    assert_eq!(result, RESULT_LINKED);
    assert!(rig.identities.unlinks.lock().unwrap().is_empty());
    assert_eq!(rig.identities.identities.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn complete_ends_when_the_session_that_started_the_link_has_ended() {
    let mut revoked = session_aged(Duration::from_secs(10));
    revoked.revoked_at = Some(now());
    let mut other_user = session_aged(Duration::from_secs(10));
    other_user.user_id = OTHER_USER.to_owned();
    let cases = [
        None,
        Some(revoked),
        Some(other_user),
        Some(session_aged(Duration::from_secs(1_000))),
    ];
    for session in cases {
        let rig = with_session(Parts::github(), session).rig();

        let result = rig
            .handler
            .complete(&context(), &completing("github", "v"))
            .await
            .unwrap();

        assert_eq!(result, "link_session_ended");
        assert!(rig.provider.exchanged.lock().unwrap().is_empty());
        assert!(rig.identities.identities.lock().unwrap().is_empty());
        assert_eq!(rig.events.types().len(), 0);
        assert_refused(&rig.audit, "unauthenticated");
    }
}

#[tokio::test]
async fn complete_ends_when_the_user_is_gone() {
    let mut parts = Parts::github();
    parts.users = InMemoryUsers::new();
    let rig = parts.rig();

    let result = rig
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap();

    assert_eq!(result, "link_session_ended");
    assert!(rig.identities.identities.lock().unwrap().is_empty());
}

#[tokio::test]
async fn complete_ends_when_the_password_changed_before_the_link_was_stored() {
    let mut parts = Parts::github();
    parts.identities.overtaken = Some(Overtaken::Account);
    let rig = parts.rig();

    let result = rig
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap();

    assert_eq!(result, "link_session_ended");
    assert!(rig.identities.identities.lock().unwrap().is_empty());
}

#[tokio::test]
async fn complete_refuses_an_account_that_belongs_to_another_user() {
    let rig = with_identity(Parts::github(), identity(OTHER_USER, PROVIDER_ID)).rig();

    let result = rig
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap();

    assert_eq!(result, "provider_account_already_linked");
    assert_eq!(rig.identities.identities.lock().unwrap().len(), 1);
    assert_eq!(rig.events.types().len(), 0);
}

#[tokio::test]
async fn complete_refuses_an_account_that_is_already_linked_to_the_user() {
    let rig = with_identity(Parts::github(), identity(USER_ID, PROVIDER_ID)).rig();

    let result = rig
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap();

    assert_eq!(result, "provider_already_linked");
}

#[tokio::test]
async fn complete_refuses_a_provider_that_the_user_has_linked_to_another_account() {
    let rig = with_identity(Parts::github(), identity(USER_ID, "gh-9")).rig();

    let result = rig
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap();

    assert_eq!(result, "provider_already_linked");
}

#[tokio::test]
async fn complete_keeps_the_refusal_of_a_link_that_loses_the_race() {
    let mut parts = Parts::github();
    parts.identities.insert_refused = Some(SocialIdentityError::ProviderAccountAlreadyLinked);

    let result = parts
        .rig()
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap();

    assert_eq!(result, "provider_account_already_linked");
}

#[tokio::test]
async fn complete_tells_the_frontend_that_the_provider_is_unavailable() {
    let mut exchange = Parts::github();
    exchange.exchange = Err(SocialFlowError::ProviderUnavailable);
    let mut profile = Parts::github();
    profile.profile = Err(SocialFlowError::ProviderUnavailable);
    for parts in [exchange, profile] {
        let result = parts
            .rig()
            .handler
            .complete(&context(), &completing("github", "v"))
            .await
            .unwrap();

        assert_eq!(result, "provider_unavailable");
    }
}

#[tokio::test]
async fn complete_answers_the_other_failures_as_errors() {
    let mut parts = Parts::github();
    parts.exchange = Err(SocialFlowError::InvalidState);
    let error = parts
        .rig()
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        SocialLinkError::Flow(SocialFlowError::InvalidState)
    ));

    let error = Parts::github()
        .rig()
        .handler
        .complete(&context(), &completing("example", "v"))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        SocialLinkError::Flow(SocialFlowError::UnsupportedProvider)
    ));

    let mut parts = Parts::github();
    parts.identities.failing = true;
    let error = parts
        .rig()
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        SocialLinkError::Identity(SocialIdentityError::Unavailable)
    ));

    let mut parts = Parts::github();
    parts.users = InMemoryUsers::failing();
    let error = parts
        .rig()
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialLinkError::Users(_)));

    let mut parts = Parts::github();
    parts.session.failing = true;
    let error = parts
        .rig()
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialLinkError::Sessions(_)));

    let mut parts = Parts::github();
    parts.events.failing = true;
    let error = parts
        .rig()
        .handler
        .complete(&context(), &completing("github", "v"))
        .await
        .unwrap_err();
    assert!(matches!(error, SocialLinkError::Events(_)));
}

#[test]
fn only_the_refusals_of_the_flow_have_a_result_code() {
    assert_eq!(SocialLinkError::SessionMissing.result_code(), None);
    assert_eq!(SocialLinkError::UserNotFound.result_code(), None);
    assert_eq!(
        SocialLinkError::AccountUnconfirmed.result_code(),
        Some("account_unconfirmed")
    );
    assert_eq!(
        SocialLinkError::StepUp(StepUpError::CodeInvalid).result_code(),
        None
    );
    assert_eq!(
        SocialLinkError::Flow(SocialFlowError::InvalidState).result_code(),
        None
    );
    assert_eq!(
        SocialLinkError::Identity(SocialIdentityError::Unavailable).result_code(),
        None
    );
}
