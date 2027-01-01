use crate::audit::doubles::assert_refused;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use shared_domain::{AuditKind, AuditSubject};
use test_support::users::record;
use user_domain::social::{SocialIdentity, SocialProvider};
use user_domain::user::UserRecord;

use super::doubles::{
    EMAIL, OTHER_USER, Parts, Racing, Rig, TOPIC, USER_ID, passkey, service, signed_in,
};
use super::{PasskeyManagementError, PasskeyManagementFailure, PasskeySummary, RemovePasskey};
use crate::command::passkey_registration::doubles::{MemoryCredentials, RecordedEvents};
use crate::command::passkey_sign_in::doubles::start;
use crate::command::social_sign_in::doubles::MemoryIdentities;
use crate::command::two_factor::doubles::{CLIENT, CODE, ENCRYPTED, MemoryStore};
use crate::step_up::StepUpError;
use crate::step_up::doubles::step_up;

fn remove(id: &str) -> RemovePasskey {
    RemovePasskey {
        id: id.to_owned(),
        two_factor_code: None,
        client_address: CLIENT.to_owned(),
    }
}

fn without_password() -> UserRecord {
    UserRecord {
        has_password: Some(false),
        ..record(USER_ID, EMAIL)
    }
}

fn github() -> SocialIdentity {
    SocialIdentity::new(
        "link".to_owned(),
        SocialProvider::Github,
        "gh-1".to_owned(),
        USER_ID.to_owned(),
        start(),
    )
}

fn two() -> Rig {
    Parts::default().rig().with([
        passkey("row-1", USER_ID, "cred-1"),
        passkey("row-2", USER_ID, "cred-2"),
        passkey("row-3", OTHER_USER, "cred-3"),
    ])
}

fn ids(rig: &Rig) -> Vec<String> {
    rig.credentials
        .all()
        .into_iter()
        .map(|credential| credential.id)
        .collect()
}

// ---- the list

#[tokio::test]
async fn the_list_answers_the_passkeys_of_the_caller_and_nothing_of_others() {
    let rig = two();
    let used = start() + Duration::from_secs(60);
    rig.credentials.rows.lock().unwrap()[1].last_used_at = Some(used);

    let listed = rig.handler.list(Some(&signed_in(USER_ID))).await.unwrap();

    assert_eq!(
        listed,
        [
            PasskeySummary {
                id: "row-1".to_owned(),
                label: "Phone".to_owned(),
                created_at: start(),
                last_used_at: None,
            },
            PasskeySummary {
                id: "row-2".to_owned(),
                label: "Phone".to_owned(),
                created_at: start(),
                last_used_at: Some(used),
            },
        ]
    );
}

#[tokio::test]
async fn the_list_of_an_account_without_passkeys_is_empty() {
    let rig = Parts::default().rig();

    let listed = rig.handler.list(Some(&signed_in(USER_ID))).await.unwrap();

    assert_eq!(listed.len(), 0);
}

#[tokio::test]
async fn the_list_refuses_a_caller_without_the_user_role_and_reports_a_failing_store() {
    let rig = two();
    for caller in [None, Some(&service())] {
        let error = rig.handler.list(caller).await.unwrap_err();
        assert!(
            matches!(error, PasskeyManagementError::Forbidden),
            "{error:?}"
        );
    }
    let failing = Parts {
        credentials: MemoryCredentials {
            failing: true,
            ..MemoryCredentials::default()
        },
        ..Parts::default()
    }
    .rig();

    let error = failing
        .handler
        .list(Some(&signed_in(USER_ID)))
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            PasskeyManagementError::Failed(PasskeyManagementFailure::Store(_))
        ),
        "{error:?}"
    );
}

// ---- the removal

#[tokio::test]
async fn a_passkey_of_the_caller_is_removed_audited_and_announced() {
    let rig = two();

    rig.handler
        .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
        .await
        .unwrap();

    assert_eq!(ids(&rig), ["row-2", "row-3"]);
    let audited = rig.audit.events();
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].kind, AuditKind::PasskeyRemoved);
    assert!(matches!(&audited[0].subject, AuditSubject::User(id) if id.to_string() == USER_ID));
    assert_eq!(audited[0].client_ip, Some(CLIENT.parse().unwrap()));
    let messages = rig.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].topic, TOPIC);
    assert_eq!(messages[0].event_type, "user.passkey_removed");
    assert_eq!(messages[0].key, USER_ID);
    let envelope: Value = serde_json::from_str(&messages[0].payload).unwrap();
    assert_eq!(envelope["data"], serde_json::json!({ "userId": USER_ID }));
}

#[tokio::test]
async fn a_passkey_of_another_user_and_an_unknown_one_are_not_found_alike() {
    for id in ["row-3", "no-such-row"] {
        let rig = two();

        let error = rig
            .handler
            .remove(Some(&signed_in(USER_ID)), &remove(id))
            .await
            .unwrap_err();

        assert!(
            matches!(error, PasskeyManagementError::NotFound),
            "{error:?}"
        );
        assert_eq!(ids(&rig), ["row-1", "row-2", "row-3"]);
        assert_eq!(rig.audit.events().len(), 0);
        assert_eq!(rig.messages().len(), 0);
    }
}

#[tokio::test]
async fn the_removal_needs_a_recent_sign_in_and_removes_nothing_without_it() {
    for session_age in [Some(Duration::from_secs(301)), None] {
        let rig = Parts {
            step_up: step_up(session_age, MemoryStore::default(), false),
            ..Parts::default()
        }
        .rig()
        .with([passkey("row-1", USER_ID, "cred-1")]);

        let error = rig
            .handler
            .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
            .await
            .unwrap_err();

        assert!(
            matches!(
                error,
                PasskeyManagementError::StepUp(StepUpError::ReauthenticationRequired)
            ),
            "{error:?}"
        );
        assert_eq!(ids(&rig), ["row-1"]);
        assert_refused(&rig.audit, "reauthentication_required");
    }
}

fn with_two_factor() -> Parts {
    Parts {
        user: UserRecord {
            two_factor_enabled: true,
            two_factor_secret: Some(ENCRYPTED.to_owned()),
            ..record(USER_ID, EMAIL)
        },
        ..Parts::default()
    }
}

#[tokio::test]
async fn an_account_with_two_factor_needs_a_valid_code() {
    let rig = with_two_factor()
        .rig()
        .with([passkey("row-1", USER_ID, "cred-1")]);
    let with_code = |code: Option<&str>| RemovePasskey {
        two_factor_code: code.map(str::to_owned),
        ..remove("row-1")
    };

    let missing = rig
        .handler
        .remove(Some(&signed_in(USER_ID)), &with_code(None))
        .await
        .unwrap_err();
    let wrong = rig
        .handler
        .remove(Some(&signed_in(USER_ID)), &with_code(Some("000000")))
        .await
        .unwrap_err();

    assert!(matches!(
        missing,
        PasskeyManagementError::StepUp(StepUpError::CodeRequired)
    ));
    assert!(matches!(
        wrong,
        PasskeyManagementError::StepUp(StepUpError::CodeInvalid)
    ));
    assert_eq!(ids(&rig), ["row-1"]);

    rig.handler
        .remove(Some(&signed_in(USER_ID)), &with_code(Some(CODE)))
        .await
        .unwrap();
    assert_eq!(ids(&rig).len(), 0);
}

#[tokio::test]
async fn a_refusal_before_the_second_factor_asks_for_no_code() {
    let rig = Parts {
        user: UserRecord {
            two_factor_enabled: true,
            two_factor_secret: Some(ENCRYPTED.to_owned()),
            ..without_password()
        },
        ..Parts::default()
    }
    .rig()
    .with([passkey("row-1", USER_ID, "cred-1")]);

    let last = rig
        .handler
        .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
        .await
        .unwrap_err();
    let unknown = rig
        .handler
        .remove(Some(&signed_in(USER_ID)), &remove("no-such-row"))
        .await
        .unwrap_err();

    assert!(
        matches!(last, PasskeyManagementError::LastSignInMethod),
        "{last:?}"
    );
    assert!(
        matches!(unknown, PasskeyManagementError::NotFound),
        "{unknown:?}"
    );
}

#[tokio::test]
async fn the_last_way_to_sign_in_of_an_account_without_a_known_password_stays() {
    for user in [
        without_password(),
        UserRecord {
            has_password: None,
            ..record(USER_ID, EMAIL)
        },
    ] {
        let rig = Parts {
            user,
            ..Parts::default()
        }
        .rig()
        .with([passkey("row-1", USER_ID, "cred-1")]);

        let error = rig
            .handler
            .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
            .await
            .unwrap_err();

        assert!(
            matches!(error, PasskeyManagementError::LastSignInMethod),
            "{error:?}"
        );
        assert_eq!(ids(&rig), ["row-1"]);
        assert_eq!(rig.audit.events().len(), 0);
        assert_eq!(rig.messages().len(), 0);
    }
}

#[tokio::test]
async fn another_way_to_sign_in_lets_the_passkey_go() {
    let known_password = Parts::default()
        .rig()
        .with([passkey("row-1", USER_ID, "cred-1")]);
    let other_passkey = Parts {
        user: without_password(),
        ..Parts::default()
    }
    .rig()
    .with([
        passkey("row-1", USER_ID, "cred-1"),
        passkey("row-2", USER_ID, "cred-2"),
    ]);
    let provider = Parts {
        user: without_password(),
        identities: MemoryIdentities {
            identities: Mutex::new(vec![github()]),
            ..Default::default()
        },
        ..Parts::default()
    }
    .rig()
    .with([passkey("row-1", USER_ID, "cred-1")]);

    for rig in [known_password, other_passkey, provider] {
        rig.handler
            .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
            .await
            .unwrap();

        assert!(!ids(&rig).contains(&"row-1".to_owned()));
    }
}

fn nothing_left(credentials: Arc<MemoryCredentials>) -> Racing {
    Racing {
        inner: credentials,
        after_delete: Some(Vec::new()),
        deleted: Mutex::new(false),
        already_gone: false,
    }
}

#[tokio::test]
async fn a_passkey_is_not_put_back_once_the_password_has_changed() {
    let rig = Parts {
        user: without_password(),
        credentials: MemoryCredentials {
            password_changed: true,
            ..Default::default()
        },
        race: Some(nothing_left),
        ..Parts::default()
    }
    .rig()
    .with([
        passkey("row-1", USER_ID, "cred-1"),
        passkey("row-2", USER_ID, "cred-2"),
    ]);

    rig.handler
        .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
        .await
        .unwrap();

    assert_eq!(ids(&rig), ["row-2"]);
}

fn gone(credentials: Arc<MemoryCredentials>) -> Racing {
    Racing {
        inner: credentials,
        after_delete: None,
        deleted: Mutex::new(false),
        already_gone: true,
    }
}

#[tokio::test]
async fn two_removals_that_leave_nothing_put_the_passkey_back() {
    let rig = Parts {
        user: without_password(),
        race: Some(nothing_left),
        ..Parts::default()
    }
    .rig()
    .with([
        passkey("row-1", USER_ID, "cred-1"),
        passkey("row-2", USER_ID, "cred-2"),
    ]);

    let error = rig
        .handler
        .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyManagementError::LastSignInMethod),
        "{error:?}"
    );
    assert_eq!(ids(&rig).len(), 2);
    assert_eq!(rig.audit.events().len(), 0);
    assert_eq!(rig.messages().len(), 0);
}

#[tokio::test]
async fn a_passkey_removed_by_another_request_meanwhile_is_not_found() {
    let rig = Parts {
        race: Some(gone),
        ..Parts::default()
    }
    .rig()
    .with([passkey("row-1", USER_ID, "cred-1")]);

    let error = rig
        .handler
        .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyManagementError::NotFound),
        "{error:?}"
    );
    assert_eq!(rig.audit.events().len(), 0);
}

#[tokio::test]
async fn the_removal_refuses_a_caller_without_the_role_and_an_account_that_is_gone() {
    let rig = two();
    for caller in [None, Some(&service())] {
        let error = rig
            .handler
            .remove(caller, &remove("row-1"))
            .await
            .unwrap_err();
        assert!(
            matches!(error, PasskeyManagementError::Forbidden),
            "{error:?}"
        );
    }
    let gone = Parts {
        users_empty: true,
        ..Parts::default()
    }
    .rig();

    let error = gone
        .handler
        .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
        .await
        .unwrap_err();

    assert!(
        matches!(error, PasskeyManagementError::Unauthenticated),
        "{error:?}"
    );
}

#[tokio::test]
async fn failing_dependencies_fail_the_removal() {
    let reads = Parts {
        credentials: MemoryCredentials {
            failing: true,
            ..MemoryCredentials::default()
        },
        ..Parts::default()
    }
    .rig();
    let deletes = Parts {
        credentials: MemoryCredentials {
            delete_failing: true,
            ..MemoryCredentials::default()
        },
        ..Parts::default()
    }
    .rig()
    .with([passkey("row-1", USER_ID, "cred-1")]);
    let providers = Parts {
        user: without_password(),
        identities: MemoryIdentities {
            failing: true,
            ..Default::default()
        },
        ..Parts::default()
    }
    .rig()
    .with([passkey("row-1", USER_ID, "cred-1")]);
    let sessions = Parts {
        step_up: step_up(Some(Duration::from_secs(10)), MemoryStore::default(), true),
        ..Parts::default()
    }
    .rig();

    for rig in [reads, deletes, providers, sessions] {
        let error = rig
            .handler
            .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
            .await
            .unwrap_err();

        assert!(
            matches!(
                error,
                PasskeyManagementError::Failed(_)
                    | PasskeyManagementError::StepUp(StepUpError::Failed(_))
            ),
            "{error:?}"
        );
    }
}

#[tokio::test]
async fn an_outbox_that_refuses_the_event_fails_the_removal_after_the_passkey_is_gone() {
    let rig = Parts {
        events: RecordedEvents {
            failing: true,
            ..Default::default()
        },
        ..Parts::default()
    }
    .rig()
    .with([passkey("row-1", USER_ID, "cred-1")]);

    let error = rig
        .handler
        .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            PasskeyManagementError::Failed(PasskeyManagementFailure::Events(_))
        ),
        "{error:?}"
    );
    assert_eq!(ids(&rig).len(), 0);
}

#[tokio::test]
async fn a_time_that_the_envelope_cannot_write_fails_the_announcement() {
    let rig = Parts {
        now: Some(std::time::SystemTime::UNIX_EPOCH - Duration::from_secs(1)),
        ..Parts::default()
    }
    .rig()
    .with([passkey("row-1", USER_ID, "cred-1")]);

    let error = rig
        .handler
        .remove(Some(&signed_in(USER_ID)), &remove("row-1"))
        .await
        .unwrap_err();

    assert!(
        matches!(
            error,
            PasskeyManagementError::Failed(PasskeyManagementFailure::Events(_))
        ),
        "{error:?}"
    );
}

#[test]
fn the_debug_form_of_a_removal_names_the_passkey_and_leaves_the_code_out() {
    let text = format!(
        "{:?}",
        RemovePasskey {
            two_factor_code: Some("123456".to_owned()),
            ..remove("row-1")
        }
    );

    assert!(text.contains("row-1"), "{text}");
    assert!(!text.contains("123456"), "{text}");
}

#[test]
fn the_errors_say_what_failed() {
    assert_eq!(
        PasskeyManagementError::NotFound.to_string(),
        "passkey not found"
    );
    assert_eq!(
        PasskeyManagementError::LastSignInMethod.to_string(),
        "the last way to sign in cannot be removed"
    );
    assert_eq!(
        PasskeyManagementError::Unauthenticated.to_string(),
        "Authentication required."
    );
}

#[tokio::test]
async fn the_racing_store_delegates_what_the_race_does_not_touch() {
    use user_domain::passkey::PasskeyCredentialStore as _;

    let stored = passkey("row-1", USER_ID, "cred-1");
    let credentials = Arc::new(MemoryCredentials::default());
    let racing = nothing_left(Arc::clone(&credentials));

    assert_eq!(
        racing.save_if_password(&stored, "hash").await.unwrap(),
        user_domain::passkey::GuardedSave::Stored
    );
    assert_eq!(
        racing.save_if_password(&stored, "hash").await.unwrap(),
        user_domain::passkey::GuardedSave::Taken
    );
    assert!(
        !racing
            .record_usage(&stored, stored.record.usage())
            .await
            .unwrap()
    );
    assert_eq!(
        racing.find_by_credential_id("cred-1").await.unwrap(),
        Some(stored)
    );
    assert!(racing.exists_by_credential_id("cred-1").await.unwrap());
    assert_eq!(racing.delete_by_user_id(USER_ID).await.unwrap(), 1);
    assert!(!racing.exists_by_credential_id("cred-1").await.unwrap());
}

#[test]
fn a_user_store_that_fails_is_a_failure_of_the_management() {
    let error = PasskeyManagementError::from(user_domain::user::UserRepositoryError::Unavailable);

    assert!(matches!(
        error,
        PasskeyManagementError::Failed(PasskeyManagementFailure::Users(_))
    ));
}
