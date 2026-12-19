//! Step definitions of the Gherkin suite, in the wording of the PHP feature files.

pub(crate) mod auth;
pub(crate) mod avatar;
mod common;
mod email_change;
mod graphql;
mod headers;
mod health_check;
mod http;
mod localization;
mod notifications;
pub(crate) mod oauth;
pub(crate) mod passkey;
pub(crate) mod passkey_sign_in;
pub(crate) mod password_reset;
mod profile;
mod rate_limit;
pub(crate) mod session;
pub(crate) mod sign_in;
pub(crate) mod social;
mod social_identity;
pub(crate) mod token_refresh;
mod two_factor;
mod users;
