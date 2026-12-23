use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use axum::http::Extensions;
use oauth_application::authorize_endpoint::owner::OwnerError;
use oauth_application::http::authorize::ResourceOwners as _;
use test_support::clock::FakeClock;
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::Principal;
use user_domain::session::{
    ClientContext, PendingTwoFactor, RefreshToken, RevocationReason, RevokedCount, Session,
    SessionStore, SessionStoreError,
};
use user_domain::user::{AccountPresence, UserRepositoryError};

use super::PrincipalResourceOwners;

const USER_ID: &str = "018dd6ba-e901-7a8c-b27d-65d122caca6b";
const EMAIL: &str = "owner@example.com";
const SESSION: &str = "session-1";

/// A store that knows one session, or fails.
#[derive(Debug)]
struct Sessions {
    session: Option<Session>,
    failing: bool,
}

#[async_trait]
impl SessionStore for Sessions {
    async fn find_pending_two_factor(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<Option<PendingTwoFactor>, SessionStoreError> {
        Ok(None)
    }

    async fn insert_session(&self, _session: &Session) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn find_session(
        &self,
        id: &str,
        _now: SystemTime,
    ) -> Result<Option<Session>, SessionStoreError> {
        if self.failing {
            return Err(SessionStoreError);
        }
        Ok(self.session.clone().filter(|session| session.id == id))
    }

    async fn revoke_session(
        &self,
        _id: &str,
        _at: SystemTime,
        _reason: RevocationReason,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn revoke_session_and_tokens(
        &self,
        _id: &str,
        _at: SystemTime,
        _reason: RevocationReason,
    ) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn revoke_by_user(
        &self,
        _user_id: &str,
        _except_session_id: Option<&str>,
        _at: SystemTime,
        _reason: RevocationReason,
    ) -> Result<RevokedCount, SessionStoreError> {
        Ok(RevokedCount::default())
    }

    async fn insert_refresh_token(&self, _token: &RefreshToken) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn find_refresh_token(
        &self,
        _token_hash: &str,
        _now: SystemTime,
    ) -> Result<Option<RefreshToken>, SessionStoreError> {
        Ok(None)
    }

    async fn refresh_tokens_of_session(
        &self,
        _session_id: &str,
    ) -> Result<Vec<RefreshToken>, SessionStoreError> {
        Ok(Vec::new())
    }

    async fn mark_rotated_if_active(
        &self,
        _token_hash: &str,
        _at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn rotate_refresh_token(
        &self,
        _old_token_hash: &str,
        _new_token: &RefreshToken,
        _at: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn mark_grace_used_if_eligible(
        &self,
        _token_hash: &str,
        _window_started_at: SystemTime,
        _now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn supersede_active(
        &self,
        _session_id: &str,
        _except_token_id: &str,
        _at: SystemTime,
    ) -> Result<u64, SessionStoreError> {
        Ok(0)
    }

    async fn save_pending_two_factor(
        &self,
        _pending: &PendingTwoFactor,
    ) -> Result<(), SessionStoreError> {
        Ok(())
    }

    async fn consume_pending_two_factor(
        &self,
        _id: &str,
        _now: SystemTime,
    ) -> Result<bool, SessionStoreError> {
        Ok(false)
    }

    async fn reserve_pending_attempt(
        &self,
        _id: &str,
        _now: SystemTime,
        _max_attempts: u32,
    ) -> Result<Option<u32>, SessionStoreError> {
        Ok(None)
    }

    async fn delete_pending_two_factor(&self, _id: &str) -> Result<bool, SessionStoreError> {
        Ok(false)
    }
}

fn session(lifetime: Duration, revoked: bool) -> Session {
    let mut session = Session::open(
        SESSION.to_owned(),
        USER_ID.to_owned(),
        ClientContext {
            ip_address: "127.0.0.1".to_owned(),
            user_agent: "test".to_owned(),
        },
        (
            SystemTime::UNIX_EPOCH,
            SystemTime::UNIX_EPOCH.checked_add(lifetime).unwrap(),
        ),
        false,
    );
    if revoked {
        session.revoked_at = Some(SystemTime::UNIX_EPOCH);
    }
    session
}

fn live() -> Sessions {
    Sessions {
        session: Some(session(Duration::from_hours(1), false)),
        failing: false,
    }
}

fn owners(users: InMemoryUsers, sessions: Sessions) -> PrincipalResourceOwners {
    PrincipalResourceOwners::new(
        Arc::new(users),
        Arc::new(sessions),
        Arc::new(FakeClock::at(
            SystemTime::UNIX_EPOCH
                .checked_add(Duration::from_mins(1))
                .unwrap(),
        )),
    )
}

fn known() -> InMemoryUsers {
    InMemoryUsers::new().with(record(USER_ID, EMAIL))
}

fn request(subject: &str, session_id: Option<&str>) -> Extensions {
    let mut extensions = Extensions::new();
    extensions.insert(Principal::new(
        subject.to_owned(),
        session_id.map(str::to_owned),
        vec!["ROLE_USER".to_owned()],
    ));
    extensions
}

#[tokio::test]
async fn the_subject_that_is_an_id_names_the_user_by_email() {
    let owner = owners(known(), live())
        .resolve(&request(USER_ID, Some(SESSION)))
        .await
        .unwrap();

    assert_eq!(owner.identifier(), EMAIL);
}

#[tokio::test]
async fn the_subject_that_is_an_email_names_the_user() {
    let owner = owners(known(), live())
        .resolve(&request(EMAIL, Some(SESSION)))
        .await
        .unwrap();

    assert_eq!(owner.identifier(), EMAIL);
}

#[tokio::test]
async fn a_request_without_principal_is_unauthenticated() {
    let error = owners(known(), live())
        .resolve(&Extensions::new())
        .await
        .unwrap_err();

    assert_eq!(
        error,
        OwnerError::Unauthenticated("Authentication required.")
    );
}

#[tokio::test]
async fn an_unknown_user_is_unauthenticated() {
    for subject in [USER_ID, EMAIL] {
        let error = owners(InMemoryUsers::new(), live())
            .resolve(&request(subject, Some(SESSION)))
            .await
            .unwrap_err();

        assert_eq!(
            error,
            OwnerError::Unauthenticated("Authentication required.")
        );
    }
}

#[tokio::test]
async fn a_failing_user_store_is_unavailable() {
    let error = owners(InMemoryUsers::failing(), live())
        .resolve(&request(EMAIL, Some(SESSION)))
        .await
        .unwrap_err();

    assert_eq!(error, OwnerError::Unavailable);
}

#[tokio::test]
async fn a_missing_revoked_or_expired_session_is_rejected() {
    let cases = [
        (live(), request(USER_ID, Some("other"))),
        (live(), request(USER_ID, None)),
        (
            Sessions {
                session: Some(session(Duration::from_hours(1), true)),
                failing: false,
            },
            request(USER_ID, Some(SESSION)),
        ),
        (
            Sessions {
                session: Some(session(Duration::from_secs(1), false)),
                failing: false,
            },
            request(USER_ID, Some(SESSION)),
        ),
    ];
    for (sessions, extensions) in cases {
        let error = owners(known(), sessions)
            .resolve(&extensions)
            .await
            .unwrap_err();

        assert_eq!(
            error,
            OwnerError::Unauthenticated("Invalid access token claims.")
        );
    }
}

#[tokio::test]
async fn a_failing_session_store_is_unavailable() {
    let sessions = Sessions {
        session: None,
        failing: true,
    };

    let error = owners(known(), sessions)
        .resolve(&request(USER_ID, Some(SESSION)))
        .await
        .unwrap_err();

    assert_eq!(error, OwnerError::Unavailable);
}

#[test]
fn only_a_uuid_of_version_one_to_eight_is_an_id() {
    use super::looks_like_uuid;

    assert!(looks_like_uuid(USER_ID));
    assert!(!looks_like_uuid("018dd6ba-e901-0a8c-b27d-65d122caca6b"));
    assert!(!looks_like_uuid("018dd6ba-e901-9a8c-b27d-65d122caca6b"));
    assert!(!looks_like_uuid("018dd6ba-e901-7a8c-b27d-65d122caca6"));
    assert!(!looks_like_uuid("018dd6ba-e901-7a8c-b27d-65d122cacazz"));
    assert!(!looks_like_uuid(EMAIL));
}

/// The settled read, answering what it holds.
#[derive(Debug)]
struct Presence(Result<bool, UserRepositoryError>);

#[async_trait::async_trait]
impl AccountPresence for Presence {
    async fn has_settled_account(&self, _email: &str) -> Result<bool, UserRepositoryError> {
        self.0.clone()
    }
}

#[tokio::test]
async fn the_directory_knows_an_account_only_by_its_exact_address() {
    use oauth_application::authorize_endpoint::owner::{
        OwnerDirectory as _, OwnerDirectoryUnavailable,
    };

    let directory = super::UserOwnerDirectory::new(Arc::new(known()), Arc::new(Presence(Ok(true))));
    let broken = super::UserOwnerDirectory::new(
        Arc::new(InMemoryUsers::failing()),
        Arc::new(Presence(Err(UserRepositoryError::Unavailable))),
    );

    assert_eq!(directory.has_account(EMAIL).await, Ok(true));
    assert_eq!(
        directory.has_account("renamed@example.com").await,
        Ok(false)
    );
    assert_eq!(
        broken.has_account(EMAIL).await,
        Err(OwnerDirectoryUnavailable)
    );
    assert_eq!(directory.has_settled_account(EMAIL).await, Ok(true));
    assert_eq!(
        broken.has_settled_account(EMAIL).await,
        Err(OwnerDirectoryUnavailable)
    );
}
