use std::time::Duration;

use crate::audit::doubles::assert_refused;
use test_support::users::InMemoryUsers;
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::user::{UserRecord, UserRepository as _};

use crate::command::regenerate_recovery_codes::SUDO_MODE_TTL;
use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    CLIENT, EMAIL, ENCRYPTED, FoundSession, Parts, PrefixCipher, SECRET, USER_ID, caller,
    session_aged, user_record,
};

fn parts_with_session(session: Option<Duration>, failing: bool) -> Parts {
    Parts {
        sessions: FoundSession {
            session: session.map(session_aged),
            failing,
        },
        ..Parts::of(user_record(false, None))
    }
}

#[tokio::test]
async fn a_session_older_than_the_window_must_sign_in_again_and_nothing_is_stored() {
    let rig = parts_with_session(Some(SUDO_MODE_TTL + Duration::from_secs(1)), false).rig();

    let result = rig.setup.setup(&caller(), CLIENT).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::ReauthenticationRequired)
    ));
    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), None);
    assert_refused(&rig.audit, "reauthentication_required");
}

#[tokio::test]
async fn an_unknown_session_and_a_token_without_one_must_sign_in_again() {
    let unknown = parts_with_session(None, false).rig();
    let sessionless = Principal::new(USER_ID.to_owned(), None, vec![ROLE_USER.to_owned()]);
    let without = parts_with_session(Some(Duration::from_secs(10)), false).rig();

    assert!(matches!(
        unknown.setup.setup(&caller(), CLIENT).await,
        Err(TwoFactorError::ReauthenticationRequired)
    ));
    assert!(matches!(
        without.setup.setup(&sessionless, CLIENT).await,
        Err(TwoFactorError::ReauthenticationRequired)
    ));
}

#[tokio::test]
async fn a_session_at_the_edge_of_the_window_may_set_up() {
    let rig = parts_with_session(Some(SUDO_MODE_TTL), false).rig();

    assert!(rig.setup.setup(&caller(), CLIENT).await.is_ok());
}

#[tokio::test]
async fn a_failing_session_store_fails_the_setup() {
    let rig = parts_with_session(Some(Duration::from_secs(10)), true).rig();

    let result = rig.setup.setup(&caller(), CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
}

#[tokio::test]
async fn the_setup_stores_the_encrypted_secret_and_returns_it_with_the_uri() {
    let rig = Parts::of(user_record(false, None)).rig();

    let setup = rig.setup.setup(&caller(), CLIENT).await.unwrap();

    assert_eq!(setup.secret, SECRET);
    assert_eq!(
        setup.otpauth_uri,
        format!("otpauth://totp/{EMAIL}?secret={SECRET}")
    );
    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), Some(ENCRYPTED));
    assert!(!stored.is_two_factor_enabled());
}

#[tokio::test]
async fn a_second_setup_replaces_the_secret() {
    let rig = Parts::of(user_record(false, Some("enc:OLD"))).rig();

    rig.setup.setup(&caller(), CLIENT).await.unwrap();

    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), Some(ENCRYPTED));
}

#[tokio::test]
async fn an_account_with_two_factor_authentication_is_a_conflict() {
    let rig = Parts::enabled().rig();

    let result = rig.setup.setup(&caller(), CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::AlreadyEnabled)));
}

#[tokio::test]
async fn a_failing_cipher_fails_the_setup_and_stores_nothing() {
    let rig = Parts {
        cipher: PrefixCipher { failing: true },
        ..Parts::of(user_record(false, None))
    }
    .rig();

    let result = rig.setup.setup(&caller(), CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), None);
}

#[tokio::test]
async fn a_failing_user_store_fails_the_setup() {
    let rig = Parts {
        save_fails: true,
        ..Parts::of(user_record(false, None))
    }
    .rig();

    let result = rig.setup.setup(&caller(), CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
}

#[tokio::test]
async fn an_account_that_is_gone_requires_authentication() {
    let rig = Parts {
        users: InMemoryUsers::new(),
        ..Parts::of(user_record(false, None))
    }
    .rig();

    let result = rig.setup.setup(&caller(), CLIENT).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::AuthenticationRequired)
    ));
}

#[tokio::test]
async fn an_unconfirmed_account_cannot_set_up_and_nothing_is_stored() {
    let rig = Parts::of(UserRecord {
        confirmed: false,
        ..user_record(false, None)
    })
    .rig();

    let result = rig.setup.setup(&caller(), CLIENT).await;

    assert!(matches!(result, Err(TwoFactorError::AccountUnconfirmed)));
    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), None);
}
