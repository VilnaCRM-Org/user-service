use std::sync::Arc;

use shared_domain::{Query as _, QueryHandler as _};
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{Principal, ROLE_USER};

use super::{ListUsers, ListUsersHandler};
use crate::error::UserReadError;
use crate::query::get_user::{AvatarUrls, UserReader};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";

fn handler() -> ListUsersHandler {
    let users = InMemoryUsers::new()
        .with(record(OWNER, "owner@example.com"))
        .with(record(OTHER, "other@example.com"));
    ListUsersHandler::new(UserReader::new(
        Arc::new(users),
        AvatarUrls::new("https://cdn.example.com", ""),
    ))
}

fn caller(subject: &str) -> Principal {
    Principal::new(subject.to_owned(), None, vec![ROLE_USER.to_owned()])
}

#[test]
fn the_query_has_its_bus_name() {
    assert_eq!(ListUsers::NAME, "ListUsers");
}

#[tokio::test]
async fn the_list_holds_only_the_record_of_the_caller() {
    let list = handler()
        .handle(ListUsers {
            caller: Some(caller(OWNER)),
        })
        .await
        .unwrap();

    assert_eq!(list.len(), 1);
    assert_eq!(list.first().map(|view| view.id.as_str()), Some(OWNER));
}

#[tokio::test]
async fn the_list_of_a_deleted_account_is_empty() {
    let list = handler()
        .handle(ListUsers {
            caller: Some(caller("8be90127-9840-4235-a6da-39b8debfb999")),
        })
        .await
        .unwrap();

    assert_eq!(list.len(), 0);
}

#[tokio::test]
async fn an_anonymous_caller_is_forbidden() {
    let error = handler()
        .handle(ListUsers { caller: None })
        .await
        .unwrap_err();

    assert_eq!(error, UserReadError::Forbidden);
}
