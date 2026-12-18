use std::sync::Arc;
use std::time::{Duration, SystemTime};

use shared_domain::QueryHandler as _;
use user_domain::access_token::{Principal, ROLE_USER};
use user_domain::social::{SocialIdentity, SocialIdentityError, SocialProvider};

use super::{
    GetSocialIdentity, ListSocialIdentities, SocialIdentitiesError, SocialIdentitiesHandler,
    SocialIdentityView,
};
use crate::command::social_sign_in::doubles::MemoryIdentities;
use crate::command::two_factor::doubles::{USER_ID, caller};

fn linked(user_id: &str) -> SocialIdentity {
    let mut identity = SocialIdentity::new(
        "identity-1".to_owned(),
        SocialProvider::Github,
        "gh-1".to_owned(),
        user_id.to_owned(),
        SystemTime::UNIX_EPOCH,
    );
    identity.touch_last_used(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(60))
            .unwrap(),
    );
    identity
}

fn handler(identities: MemoryIdentities) -> SocialIdentitiesHandler {
    SocialIdentitiesHandler::new(Arc::new(identities))
}

fn seeded() -> SocialIdentitiesHandler {
    let identities = MemoryIdentities::default();
    identities.identities.lock().unwrap().extend([
        linked(USER_ID),
        linked("018dd6ba-e901-7a8c-b27d-65d122caca6c"),
    ]);
    handler(identities)
}

#[tokio::test]
async fn the_list_has_only_the_providers_of_the_caller() {
    let views = seeded()
        .handle(ListSocialIdentities {
            caller: Some(caller()),
        })
        .await
        .unwrap();

    assert_eq!(
        views,
        vec![SocialIdentityView {
            provider: SocialProvider::Github,
            created_at: SystemTime::UNIX_EPOCH,
            last_used_at: SystemTime::UNIX_EPOCH + Duration::from_secs(60),
        }]
    );
}

#[tokio::test]
async fn one_provider_is_found_by_its_name_in_any_case() {
    let view = seeded()
        .handle(GetSocialIdentity {
            caller: Some(caller()),
            name: "GitHub".to_owned(),
        })
        .await
        .unwrap();

    assert_eq!(view.unwrap().provider, SocialProvider::Github);
}

#[tokio::test]
async fn an_unknown_or_unlinked_provider_is_no_resource() {
    for name in ["example", "google"] {
        let view = seeded()
            .handle(GetSocialIdentity {
                caller: Some(caller()),
                name: name.to_owned(),
            })
            .await
            .unwrap();

        assert_eq!(view, None);
    }
}

#[tokio::test]
async fn an_anonymous_caller_or_one_without_the_role_is_forbidden() {
    let without_role = Principal::new(USER_ID.to_owned(), None, vec![]);
    for who in [None, Some(without_role)] {
        let list = seeded()
            .handle(ListSocialIdentities {
                caller: who.clone(),
            })
            .await;
        let get = seeded()
            .handle(GetSocialIdentity {
                caller: who,
                name: "github".to_owned(),
            })
            .await;

        assert_eq!(list, Err(SocialIdentitiesError::Forbidden));
        assert_eq!(get, Err(SocialIdentitiesError::Forbidden));
    }
    assert!(caller().has_role(ROLE_USER));
}

#[tokio::test]
async fn a_store_that_fails_is_reported() {
    let failing = || {
        handler(MemoryIdentities {
            failing: true,
            ..MemoryIdentities::default()
        })
    };

    let list = failing()
        .handle(ListSocialIdentities {
            caller: Some(caller()),
        })
        .await;
    let get = failing()
        .handle(GetSocialIdentity {
            caller: Some(caller()),
            name: "github".to_owned(),
        })
        .await;

    let unavailable = SocialIdentitiesError::Unavailable(SocialIdentityError::Unavailable);
    assert_eq!(list, Err(unavailable));
    assert_eq!(get, Err(unavailable));
}
