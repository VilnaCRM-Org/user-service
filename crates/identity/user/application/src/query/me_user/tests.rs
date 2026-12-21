use std::sync::Arc;

use shared_domain::{Query as _, QueryHandler as _};
use test_support::users::{InMemoryUsers, record};
use user_domain::access_token::{Principal, ROLE_USER};

use super::{MeUser, MeUserHandler};
use crate::error::UserReadError;
use crate::query::get_user::{AvatarUrls, UserReader};

const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";

fn handler() -> MeUserHandler {
    MeUserHandler::new(UserReader::new(
        Arc::new(InMemoryUsers::new().with(record(OWNER, "owner@example.com"))),
        AvatarUrls::new("https://cdn.example.com", ""),
    ))
}

fn caller(subject: &str) -> Principal {
    Principal::new(subject.to_owned(), None, vec![ROLE_USER.to_owned()])
}

#[test]
fn the_query_has_its_bus_name() {
    assert_eq!(MeUser::NAME, "MeUser");
}

#[tokio::test]
async fn the_caller_reads_the_own_account() {
    let view = handler()
        .handle(MeUser {
            caller: Some(caller(OWNER)),
        })
        .await
        .unwrap();

    assert_eq!(view.map(|view| view.id), Some(OWNER.to_owned()));
}

#[tokio::test]
async fn a_deleted_account_reads_as_none() {
    let view = handler()
        .handle(MeUser {
            caller: Some(caller("8be90127-9840-4235-a6da-39b8debfb999")),
        })
        .await
        .unwrap();

    assert_eq!(view, None);
}

#[tokio::test]
async fn an_anonymous_caller_is_forbidden() {
    let error = handler().handle(MeUser { caller: None }).await.unwrap_err();

    assert_eq!(error, UserReadError::Forbidden);
}
