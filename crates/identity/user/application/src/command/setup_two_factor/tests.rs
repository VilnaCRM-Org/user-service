use test_support::users::InMemoryUsers;
use user_domain::user::UserRepository as _;

use crate::command::two_factor::TwoFactorError;
use crate::command::two_factor::doubles::{
    EMAIL, ENCRYPTED, Parts, PrefixCipher, SECRET, USER_ID, caller, user_record,
};

#[tokio::test]
async fn the_setup_stores_the_encrypted_secret_and_returns_it_with_the_uri() {
    let rig = Parts::of(user_record(false, None)).rig();

    let setup = rig.setup.setup(&caller()).await.unwrap();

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

    rig.setup.setup(&caller()).await.unwrap();

    let stored = rig.users.find_by_id(USER_ID).await.unwrap().unwrap();
    assert_eq!(stored.two_factor_secret(), Some(ENCRYPTED));
}

#[tokio::test]
async fn an_account_with_two_factor_authentication_is_a_conflict() {
    let rig = Parts::enabled().rig();

    let result = rig.setup.setup(&caller()).await;

    assert!(matches!(result, Err(TwoFactorError::AlreadyEnabled)));
}

#[tokio::test]
async fn a_failing_cipher_fails_the_setup_and_stores_nothing() {
    let rig = Parts {
        cipher: PrefixCipher { failing: true },
        ..Parts::of(user_record(false, None))
    }
    .rig();

    let result = rig.setup.setup(&caller()).await;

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

    let result = rig.setup.setup(&caller()).await;

    assert!(matches!(result, Err(TwoFactorError::Failed(_))));
}

#[tokio::test]
async fn an_account_that_is_gone_requires_authentication() {
    let rig = Parts {
        users: InMemoryUsers::new(),
        ..Parts::of(user_record(false, None))
    }
    .rig();

    let result = rig.setup.setup(&caller()).await;

    assert!(matches!(
        result,
        Err(TwoFactorError::AuthenticationRequired)
    ));
}
