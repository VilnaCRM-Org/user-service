//! The query fields `socialIdentity(id)` and `socialIdentities(first, last, before, after)`, and
//! the `SocialIdentity` type.
//!
//! The owner is the caller, taken from the access token; the type has the provider and two moments
//! and never the provider account id. The IRI of a linked provider is not a REST resource, it only
//! gives the type an identifier.

use std::sync::Arc;

use async_graphql::{Context, ID, Object};
use shared_application::graphql::{CursorConnection, PageArgs, Resource, cursor, problem_to_error};
use shared_domain::QueryBus;
use user_domain::access_token::Principal;

use crate::http::resend_confirmation::atom;
use crate::problem::social_identity::of_identities;
use crate::query::social_identities::{
    GetSocialIdentity, ListSocialIdentities, SocialIdentityView,
};

/// The IRI of a linked provider is this prefix, a `/` and the provider.
pub const SOCIAL_IDENTITY_IRI: &str = "/api/social_identities";

/// A linked provider as the GraphQL schema shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialIdentity {
    provider: String,
    created_at: String,
    last_used_at: String,
}

/// Read model of a linked social provider, as shown to its owner.
///
/// It deliberately carries neither the provider account id nor any token.
#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no field descriptions"
)]
#[Object]
impl SocialIdentity {
    pub async fn id(&self) -> ID {
        ID(format!("{SOCIAL_IDENTITY_IRI}/{}", self.provider))
    }

    pub async fn provider(&self) -> String {
        self.provider.clone()
    }

    pub async fn created_at(&self) -> String {
        self.created_at.clone()
    }

    pub async fn last_used_at(&self) -> String {
        self.last_used_at.clone()
    }

    #[graphql(name = "_id")]
    pub async fn raw_id(&self) -> String {
        self.provider.clone()
    }
}

impl Resource for SocialIdentity {
    const NAME: &'static str = "SocialIdentity";
}

impl From<&SocialIdentityView> for SocialIdentity {
    fn from(view: &SocialIdentityView) -> Self {
        Self {
            provider: view.provider.as_str().to_owned(),
            created_at: atom(view.created_at),
            last_used_at: atom(view.last_used_at),
        }
    }
}

/// The provider that an identifier names: its last path segment, as PHP's `basename` reads it.
fn requested_provider(id: &str) -> &str {
    id.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}

/// The query fields `socialIdentity` and `socialIdentities`.
#[derive(Debug, Default)]
pub struct SocialIdentityQuery;

#[Object]
#[expect(
    clippy::too_many_arguments,
    reason = "the four arguments of a cursor connection plus the context of the expansion"
)]
impl SocialIdentityQuery {
    /// Read model of a linked social provider, as shown to its owner.
    ///
    /// It deliberately carries neither the provider account id nor any token.
    #[graphql(name = "socialIdentity")]
    async fn social_identity(
        &self,
        ctx: &Context<'_>,
        id: ID,
    ) -> async_graphql::Result<Option<SocialIdentity>> {
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let view = queries
            .ask(GetSocialIdentity {
                caller: ctx.data_opt::<Principal>().cloned(),
                name: requested_provider(id.as_str()).to_owned(),
            })
            .await
            .map_err(|error| problem_to_error(of_identities(error)))?;
        Ok(view.as_ref().map(SocialIdentity::from))
    }

    /// Read model of a linked social provider, as shown to its owner.
    ///
    /// It deliberately carries neither the provider account id nor any token.
    #[graphql(name = "socialIdentities")]
    async fn social_identities(
        &self,
        ctx: &Context<'_>,
        #[graphql(desc = "Returns the first n elements from the list.")] first: Option<i32>,
        #[graphql(desc = "Returns the last n elements from the list.")] last: Option<i32>,
        #[graphql(
            desc = "Returns the elements in the list that come before the specified cursor."
        )]
        before: Option<String>,
        #[graphql(desc = "Returns the elements in the list that come after the specified cursor.")]
        after: Option<String>,
    ) -> async_graphql::Result<Option<CursorConnection<SocialIdentity>>> {
        let queries = ctx.data::<Arc<dyn QueryBus>>()?;
        let own = queries
            .ask(ListSocialIdentities {
                caller: ctx.data_opt::<Principal>().cloned(),
            })
            .await
            .map_err(|error| problem_to_error(of_identities(error)))?;
        let total = u64::try_from(own.len()).unwrap_or(u64::MAX);
        let args = PageArgs {
            first,
            last,
            before,
            after,
        };
        let window = cursor::window(&args, total).map_err(problem_to_error)?;
        let skipped = usize::try_from(window.start).unwrap_or(usize::MAX);
        let shown = usize::try_from(window.len()).unwrap_or(usize::MAX);
        let items = own
            .iter()
            .skip(skipped)
            .take(shown)
            .map(SocialIdentity::from)
            .collect();
        Ok(Some(CursorConnection::new(items, window, total)))
    }
}

#[cfg(test)]
mod tests;
