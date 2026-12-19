//! Step definitions of the Gherkin suite, in the wording of the PHP feature files.

pub(crate) mod auth;
mod auth_gate;
pub(crate) mod avatar;
mod common;
mod email_change;
mod errors;
mod graphql;
pub(crate) mod graphql_auth;
mod headers;
mod health_check;
mod http;
mod input;
mod localization;
mod notifications;
pub(crate) mod oauth;
pub(crate) mod passkey;
pub(crate) mod passkey_sign_in;
pub(crate) mod password_reset;
pub(crate) mod profile;
mod rate_limit;
pub(crate) mod session;
pub(crate) mod sign_in;
pub(crate) mod social;
mod social_identity;
pub(crate) mod token_refresh;
mod two_factor;
mod users;
