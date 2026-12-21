use std::sync::Arc;

use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{Principal, ROLE_SERVICE, ROLE_USER};
use user_domain::user::{UserRepository as _, UserRepositoryError};

use super::UserReader;
use crate::error::UserReadError;
use crate::query::get_user::{AvatarUrls, RequestUser};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";
const MISSING: &str = "8be90127-9840-4235-a6da-39b8debfb222";

fn reader(users: InMemoryUsers) -> UserReader {
    UserReader::new(
        Arc::new(users),
        AvatarUrls::new("https://cdn.example.com", ""),
    )
}

fn stocked() -> UserReader {
    reader(
        InMemoryUsers::new()
            .with(record(OWNER, "owner@example.com"))
            .with(record(OTHER, "other@example.com")),
    )
}

fn caller(subject: &str, role: &str) -> Principal {
    Principal::new(subject.to_owned(), None, vec![role.to_owned()])
}

#[tokio::test]
async fn the_owner_reads_the_own_record() {
    let owner = caller(OWNER, ROLE_USER);

    let view = stocked().item(OWNER, Some(&owner)).await.unwrap();

    assert_eq!(view.id, OWNER);
    assert_eq!(view.two_factor_enabled, Some(false));
}

#[tokio::test]
async fn the_id_may_be_written_in_upper_case() {
    let owner = caller(OWNER, ROLE_USER);

    let view = stocked()
        .item(&OWNER.to_uppercase(), Some(&owner))
        .await
        .unwrap();

    assert_eq!(view.id, OWNER);
}

#[tokio::test]
async fn another_users_record_is_forbidden() {
    let owner = caller(OWNER, ROLE_USER);

    let error = stocked().item(OTHER, Some(&owner)).await.unwrap_err();

    assert_eq!(error, UserReadError::Forbidden);
}

#[tokio::test]
async fn a_missing_user_is_not_found_for_a_signed_in_caller() {
    let owner = caller(OWNER, ROLE_USER);

    for id in [MISSING, "aaaaaa", "8be90127-9840-4235-a6da-39b8debfb221a"] {
        let error = stocked().item(id, Some(&owner)).await.unwrap_err();

        assert_eq!(error, UserReadError::NotFound);
    }
}

#[tokio::test]
async fn a_caller_without_the_user_role_is_forbidden_before_any_lookup() {
    let service = caller(OWNER, ROLE_SERVICE);

    assert_eq!(
        stocked().item(MISSING, Some(&service)).await.unwrap_err(),
        UserReadError::Forbidden
    );
    assert_eq!(
        stocked().item(OWNER, None).await.unwrap_err(),
        UserReadError::Forbidden
    );
    assert_eq!(
        stocked().own(Some(&service)).await.unwrap_err(),
        UserReadError::Forbidden
    );
    assert_eq!(
        stocked().own(None).await.unwrap_err(),
        UserReadError::Forbidden
    );
}

#[tokio::test]
async fn an_unavailable_store_is_reported() {
    let owner = caller(OWNER, ROLE_USER);
    let failing = reader(InMemoryUsers::failing());

    assert_eq!(
        failing.item(OWNER, Some(&owner)).await.unwrap_err(),
        UserReadError::Unavailable(UserRepositoryError::Unavailable)
    );
    assert_eq!(
        failing.own(Some(&owner)).await.unwrap_err(),
        UserReadError::Unavailable(UserRepositoryError::Unavailable)
    );
}

#[tokio::test]
async fn the_own_record_is_the_one_of_the_token() {
    let owner = caller(OWNER, ROLE_USER);

    let view = stocked().own(Some(&owner)).await.unwrap().unwrap();

    assert_eq!(view.id, OWNER);
    assert_eq!(view.email, "owner@example.com");
}

#[tokio::test]
async fn the_own_record_of_a_deleted_account_is_none() {
    let ghost = caller(MISSING, ROLE_USER);

    assert_eq!(stocked().own(Some(&ghost)).await.unwrap(), None);
}

async fn loaded_by_the_gate(subject: &str) -> RequestUser {
    let user = stocked_users().find_by_id(subject).await.unwrap().unwrap();
    RequestUser::new(subject, user)
}

fn stocked_users() -> InMemoryUsers {
    InMemoryUsers::new()
        .with(record(OWNER, "owner@example.com"))
        .with(record(OTHER, "other@example.com"))
}

#[tokio::test]
async fn the_own_record_is_the_one_the_gate_loaded_without_a_second_read() {
    let owner = caller(OWNER, ROLE_USER);
    let failing = reader(InMemoryUsers::failing());

    let view = loaded_by_the_gate(OWNER)
        .await
        .scope(async { failing.own(Some(&owner)).await })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(view.id, OWNER);
    assert_eq!(view.email, "owner@example.com");
}

#[tokio::test]
async fn an_account_the_gate_loaded_for_another_subject_is_not_used() {
    let owner = caller(OWNER, ROLE_USER);

    let view = loaded_by_the_gate(OTHER)
        .await
        .scope(async { stocked().own(Some(&owner)).await })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(view.id, OWNER);
}

#[tokio::test]
async fn the_item_read_always_goes_to_the_store_because_writes_precede_it() {
    let owner = caller(OWNER, ROLE_USER);
    let failing = reader(InMemoryUsers::failing());

    let error = loaded_by_the_gate(OWNER)
        .await
        .scope(async { failing.item(OWNER, Some(&owner)).await })
        .await
        .unwrap_err();

    assert_eq!(
        error,
        UserReadError::Unavailable(UserRepositoryError::Unavailable)
    );
}
