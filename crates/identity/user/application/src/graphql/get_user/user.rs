//! The GraphQL type `User`.

use async_graphql::{ID, Object};
use shared_application::graphql::Resource;

use crate::http::get_user::document::USER_IRI;
use crate::query::get_user::UserView;

/// A user as the GraphQL schema shows it.
///
/// The type is an object with methods and not a derived one, because a doc comment of a derived
/// type or field becomes its schema description and the contract has none, except for
/// `hasPassword`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    id: ID,
    confirmed: bool,
    two_factor_enabled: Option<bool>,
    has_password: Option<bool>,
    pending_email: Option<String>,
    avatar_url: Option<String>,
    email: String,
    initials: String,
}

#[expect(
    missing_docs,
    reason = "the macro-generated resolvers must stay without doc comments: the contract snapshot has no descriptions"
)]
#[Object]
impl User {
    pub async fn id(&self) -> ID {
        self.id.clone()
    }

    pub async fn confirmed(&self) -> bool {
        self.confirmed
    }

    pub async fn two_factor_enabled(&self) -> Option<bool> {
        self.two_factor_enabled
    }

    /// Whether the account has a password set (false for social sign-in only accounts).
    pub async fn has_password(&self) -> Option<bool> {
        self.has_password
    }

    pub async fn pending_email(&self) -> Option<String> {
        self.pending_email.clone()
    }

    pub async fn avatar_url(&self) -> Option<String> {
        self.avatar_url.clone()
    }

    pub async fn email(&self) -> String {
        self.email.clone()
    }

    pub async fn initials(&self) -> String {
        self.initials.clone()
    }
}

impl From<&UserView> for User {
    fn from(view: &UserView) -> Self {
        Self {
            id: ID(format!("{USER_IRI}/{}", view.id)),
            confirmed: view.confirmed,
            two_factor_enabled: view.two_factor_enabled,
            has_password: Some(view.has_password),
            pending_email: view.pending_email.clone(),
            avatar_url: view.avatar_url.clone(),
            email: view.email.clone(),
            initials: view.initials.clone(),
        }
    }
}

impl Resource for User {
    const NAME: &'static str = "User";
}

#[cfg(test)]
mod tests;
