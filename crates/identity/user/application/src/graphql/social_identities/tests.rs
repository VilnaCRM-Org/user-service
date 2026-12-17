use std::any::TypeId;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_graphql::{EmptyMutation, EmptySubscription, Request, Schema};
use async_trait::async_trait;
use serde_json::{Value, json};
use shared_domain::{ErasedBusError, ErasedMessage, QueryBus};
use user_domain::access_token::Principal;
use user_domain::social::{SocialIdentityError, SocialProvider};

use super::{SocialIdentityQuery, requested_provider};
use crate::query::social_identities::{
    GetSocialIdentity, ListSocialIdentities, SocialIdentitiesError, SocialIdentityView,
};
use crate::testing::signed_in;

/// Answers the two queries from `views`, or refuses them.
#[derive(Debug)]
struct Queries {
    views: Vec<SocialIdentityView>,
    failing: bool,
}

#[async_trait]
impl QueryBus for Queries {
    async fn ask_erased(
        &self,
        _query_type: TypeId,
        name: &'static str,
        query: ErasedMessage,
    ) -> Result<ErasedMessage, ErasedBusError> {
        if self.failing {
            return Err(ErasedBusError::Handler(Box::new(
                SocialIdentitiesError::Unavailable(SocialIdentityError::Unavailable),
            )));
        }
        let denied = || ErasedBusError::Handler(Box::new(SocialIdentitiesError::Forbidden));
        let query = match query.downcast::<ListSocialIdentities>() {
            Ok(list) if list.caller.is_none() => return Err(denied()),
            Ok(_list) => return Ok(Box::new(self.views.clone())),
            Err(other) => other,
        };
        let Ok(get) = query.downcast::<GetSocialIdentity>() else {
            return Err(ErasedBusError::NotRegistered { message: name });
        };
        if get.caller.is_none() {
            return Err(denied());
        }
        let found: Option<SocialIdentityView> = self
            .views
            .iter()
            .find(|view| view.provider.as_str() == get.name)
            .cloned();
        Ok(Box::new(found))
    }
}

fn view(provider: SocialProvider) -> SocialIdentityView {
    SocialIdentityView {
        provider,
        created_at: SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_hours(24))
            .unwrap(),
        last_used_at: SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_hours(48))
            .unwrap(),
    }
}

fn queries() -> Queries {
    Queries {
        views: vec![view(SocialProvider::Github), view(SocialProvider::Google)],
        failing: false,
    }
}

async fn run(queries: Queries, query: &str, caller: Option<Principal>) -> async_graphql::Response {
    let bus: Arc<dyn QueryBus> = Arc::new(queries);
    let schema = Schema::build(SocialIdentityQuery, EmptyMutation, EmptySubscription)
        .data(bus)
        .finish();
    let mut request = Request::new(query);
    if let Some(principal) = caller {
        request = request.data(principal);
    }
    schema.execute(request).await
}

fn owner() -> Principal {
    signed_in("8be90127-9840-4235-a6da-39b8debfb220")
}

fn data(response: async_graphql::Response) -> Value {
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    response.data.into_json().unwrap()
}

#[tokio::test]
async fn the_collection_lists_the_providers_with_their_moments() {
    let response = run(
        queries(),
        "{ socialIdentities { edges { node { id _id provider createdAt lastUsedAt } } totalCount } }",
        Some(owner()),
    )
    .await;

    let data = data(response);
    let connection = &data["socialIdentities"];
    assert_eq!(connection["totalCount"], 2);
    assert_eq!(
        connection["edges"][0]["node"],
        json!({
            "id": "/api/social_identities/github",
            "_id": "github",
            "provider": "github",
            "createdAt": "1970-01-02T00:00:00+00:00",
            "lastUsedAt": "1970-01-03T00:00:00+00:00",
        })
    );
}

#[tokio::test]
async fn the_collection_can_be_paged() {
    let response = run(
        queries(),
        "{ socialIdentities(first: 1) { edges { node { provider } } } }",
        Some(owner()),
    )
    .await;

    let data = data(response);
    let edges = data["socialIdentities"]["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 1);
}

#[tokio::test]
async fn a_bad_page_is_reported() {
    let response = run(
        queries(),
        "{ socialIdentities(first: -1) { totalCount } }",
        Some(owner()),
    )
    .await;

    assert_eq!(response.errors.len(), 1);
}

#[tokio::test]
async fn one_provider_is_read_by_the_last_segment_of_its_identifier() {
    for id in [
        "/api/social_identities/github",
        "github",
        "/api/social_identities/github/",
    ] {
        let response = run(
            queries(),
            &format!("{{ socialIdentity(id: \"{id}\") {{ provider }} }}"),
            Some(owner()),
        )
        .await;

        assert_eq!(
            data(response)["socialIdentity"]["provider"],
            "github",
            "{id}"
        );
    }
}

#[tokio::test]
async fn a_provider_that_is_not_linked_is_null() {
    let response = run(
        Queries {
            views: Vec::new(),
            failing: false,
        },
        "{ socialIdentity(id: \"/api/social_identities/github\") { provider } }",
        Some(owner()),
    )
    .await;

    assert_eq!(data(response)["socialIdentity"], Value::Null);
}

#[tokio::test]
async fn an_anonymous_caller_is_denied() {
    let one = run(
        queries(),
        "{ socialIdentity(id: \"github\") { provider } }",
        None,
    )
    .await;
    let all = run(queries(), "{ socialIdentities { totalCount } }", None).await;

    assert_eq!(one.errors[0].message, "Access Denied.");
    assert_eq!(all.errors[0].message, "Access Denied.");
}

#[tokio::test]
async fn a_store_that_fails_is_an_error() {
    let failing = || Queries {
        views: Vec::new(),
        failing: true,
    };

    let one = run(
        failing(),
        "{ socialIdentity(id: \"github\") { provider } }",
        Some(owner()),
    )
    .await;
    let all = run(
        failing(),
        "{ socialIdentities { totalCount } }",
        Some(owner()),
    )
    .await;

    assert_eq!(one.errors.len(), 1);
    assert_eq!(all.errors.len(), 1);
}

#[tokio::test]
async fn a_schema_without_the_query_bus_reports_it() {
    let schema = Schema::build(SocialIdentityQuery, EmptyMutation, EmptySubscription).finish();

    let one = schema
        .execute(Request::new(
            "{ socialIdentity(id: \"github\") { provider } }",
        ))
        .await;
    let all = schema
        .execute(Request::new("{ socialIdentities { totalCount } }"))
        .await;

    assert_eq!(one.errors.len(), 1);
    assert_eq!(all.errors.len(), 1);
}

#[test]
fn the_provider_is_the_last_segment() {
    assert_eq!(
        requested_provider("/api/social_identities/google"),
        "google"
    );
    assert_eq!(requested_provider("google/"), "google");
    assert_eq!(requested_provider(""), "");
}
