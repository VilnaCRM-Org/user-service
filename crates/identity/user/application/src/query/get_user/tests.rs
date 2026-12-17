use std::sync::Arc;

use shared_domain::{Query as _, QueryHandler as _};
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{Principal, ROLE_USER};

use super::{AvatarUrls, GetUser, GetUserHandler, UserReader};
use crate::error::UserReadError;

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";

fn handler() -> GetUserHandler {
    let users = InMemoryUsers::new()
        .with(record(OWNER, "owner@example.com"))
        .with(record(OTHER, "other@example.com"));
    GetUserHandler::new(UserReader::new(
        Arc::new(users),
        AvatarUrls::new("https://cdn.example.com", ""),
    ))
}

fn owner() -> Principal {
    Principal::new(OWNER.to_owned(), None, vec![ROLE_USER.to_owned()])
}

#[test]
fn the_query_has_its_bus_name() {
    assert_eq!(GetUser::NAME, "GetUser");
}

#[tokio::test]
async fn the_handler_reads_the_record_of_the_owner() {
    let view = handler()
        .handle(GetUser {
            id: OWNER.to_owned(),
            caller: Some(owner()),
        })
        .await
        .unwrap();

    assert_eq!(view.id, OWNER);
}

#[tokio::test]
async fn the_handler_refuses_another_users_record() {
    let error = handler()
        .handle(GetUser {
            id: OTHER.to_owned(),
            caller: Some(owner()),
        })
        .await
        .unwrap_err();

    assert_eq!(error, UserReadError::Forbidden);
}
