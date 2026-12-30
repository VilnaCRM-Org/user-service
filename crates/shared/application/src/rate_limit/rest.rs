//! The limiters of the REST endpoints, in the order of the PHP `ApiRateLimitRequestResolver`.
//!
//! Paths are matched on the decoded path with hand-written matchers; each matcher says in its
//! doc which PHP pattern it is.

use super::catalogue::SIGNUP_MAIL_IP;
use super::request::{
    Callers, PendingSessions, RequestFacts, client_id, pending_session_id, top_level_email,
};
use super::target::Target;

const SIGNIN: &str = "/api/signin";
const PASSKEY_SIGNIN_OPTIONS: &str = "/api/passkeys/signin/options";
const PASSKEY_SIGNIN_COMPLETE: &str = "/api/passkeys/signin/complete";
const PASSKEY_SIGNUP_COMPLETE: &str = "/api/passkeys/signup/complete";
const SIGNIN_TWO_FACTOR: &str = "/api/signin/2fa";
const USERS: &str = "/api/users";
const SOCIAL_PREFIX: &str = "/api/auth/social/";

/// Whether the path is below `/api/`: the requests that the limiters watch.
#[must_use]
pub fn is_api_path(path: &str) -> bool {
    path.starts_with("/api/")
}

/// The name of the global limiter of a request.
#[must_use]
pub const fn global_limiter(authenticated: bool) -> &'static str {
    if authenticated {
        "global_api_authenticated"
    } else {
        "global_api_anonymous"
    }
}

/// Whether the path is `/api/users` with an optional `.format`, i.e. `^/api/users(?:\.[^/]+)?$`.
fn is_users_collection(path: &str) -> bool {
    path.strip_prefix(USERS)
        .is_some_and(|rest| rest.is_empty() || is_format(rest))
}

/// `.format`: a dot and at least one character that is not a slash.
fn is_format(text: &str) -> bool {
    text.strip_prefix('.')
        .is_some_and(|format| !format.is_empty() && !format.contains('/'))
}

/// The user id of `^/api/users/([^/.]+)(?:\.[^/]+)?$`, except the routes `batch` and `confirm`.
fn user_item_id(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("/api/users/")?;
    let end = rest.find(['/', '.']).unwrap_or(rest.len());
    let (id, format) = rest.split_at(end);
    if id.is_empty() || (!format.is_empty() && !is_format(format)) {
        return None;
    }
    (!matches!(id, "batch" | "confirm")).then_some(id)
}

/// The user id of `^/api/users/([^/]+)/resend-confirmation-email$`.
fn resend_target(path: &str) -> Option<&str> {
    let id = path
        .strip_prefix("/api/users/")?
        .strip_suffix("/resend-confirmation-email")?;
    (!id.is_empty() && !id.contains('/')).then_some(id)
}

/// `^/api/passkeys/(signup|register)/(options|complete)$`.
fn is_passkey_registration(path: &str) -> bool {
    path.strip_prefix("/api/passkeys/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(kind, step)| {
            matches!(kind, "signup" | "register") && matches!(step, "options" | "complete")
        })
}

/// `^/api/social-identities/[^/]+/link$`.
fn is_social_link(path: &str) -> bool {
    path.strip_prefix("/api/social-identities/")
        .and_then(|rest| rest.strip_suffix("/link"))
        .is_some_and(|provider| !provider.is_empty() && !provider.contains('/'))
}

/// `^/api/passkeys/[^/]+$`: a passkey of the caller.
fn is_passkey_item(path: &str) -> bool {
    path.strip_prefix("/api/passkeys/")
        .is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

/// `^/api/users/[^/]+/avatar$`.
fn is_avatar(path: &str) -> bool {
    path.strip_prefix("/api/users/")
        .and_then(|rest| rest.strip_suffix("/avatar"))
        .is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

/// The OAuth social route: `initiate` for `^/api/auth/social/[^/]+$`, `callback` for
/// `^/api/auth/social/[^/]+/callback$`.
fn social_limiter(path: &str) -> Option<&'static str> {
    let rest = path.strip_prefix(SOCIAL_PREFIX)?;
    let plain = |provider: &str| !provider.is_empty() && !provider.contains('/');
    match rest.strip_suffix("/callback") {
        Some(provider) if plain(provider) => Some("oauth_social_callback"),
        _ if plain(rest) => Some("oauth_social_initiate"),
        _ => None,
    }
}

/// The limiters of the REST endpoints that the PHP resolver lists before the GraphQL ones.
/// [`avatar`] follows the GraphQL targets.
pub async fn endpoint_targets(
    facts: &RequestFacts<'_>,
    callers: &Callers,
    sessions: &dyn PendingSessions,
) -> Vec<Target> {
    let path = facts.decoded_path();
    let method = facts.method();
    let mut found = singles(facts, &path, &method);
    found.extend(user_mutation(&path, &method));
    found.extend(resend(facts, &path, &method));
    found.extend(authenticated_security(facts, callers, &path, &method));
    found.extend(passkey_management(facts, callers, &path, &method));
    found.extend(sign_in(facts, &path, &method));
    found.extend(sign_in_two_factor(facts, sessions, &path, &method).await);
    found.extend(two_factor_setup(facts, callers, &path, &method));
    // Last of the endpoint limiters: a request that one of their shorter windows refuses takes nothing
    // from the day of the client.
    found.extend(
        orders_signup_mail(&path, &method).then(|| Target::ip(SIGNUP_MAIL_IP, facts.client_ip)),
    );
    found
}

fn singles(facts: &RequestFacts<'_>, path: &str, method: &str) -> Vec<Target> {
    let ip = |limiter| Target::ip(limiter, facts.client_ip);
    [
        registration(path, method).map(ip),
        token_exchange(facts, path, method),
        (method == "PATCH" && path == "/api/users/confirm").then(|| ip("email_confirmation")),
        (matches!(method, "GET" | "HEAD") && is_users_collection(path))
            .then(|| ip("user_collection")),
        (method == "POST" && path == "/api/reset-password").then(|| ip("password_reset_ip")),
        (method == "POST" && path == "/api/reset-password/confirm")
            .then(|| ip("password_reset_confirm")),
        social(path, method).map(ip),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn registration(path: &str, method: &str) -> Option<&'static str> {
    (method == "POST" && (is_users_collection(path) || is_passkey_registration(path)))
        .then_some("registration")
}

/// Whether the request asks for a confirmation mail without a proof of who asks: the sign-up with a
/// password, the last step of the sign-up with a passkey, and the resend. A batch needs a service
/// token, so only the daily limit of all clients counts it.
fn orders_signup_mail(path: &str, method: &str) -> bool {
    method == "POST"
        && (is_users_collection(path)
            || path == PASSKEY_SIGNUP_COMPLETE
            || resend_target(path).is_some())
}

fn social(path: &str, method: &str) -> Option<&'static str> {
    if matches!(method, "GET" | "HEAD") {
        social_limiter(path)
    } else {
        None
    }
}

fn token_exchange(facts: &RequestFacts<'_>, path: &str, method: &str) -> Option<Target> {
    if method != "POST" {
        return None;
    }
    match path {
        "/api/oauth/token" => Some(Target::client("oauth_token", &client_id(facts))),
        "/api/token" => Some(Target::ip("refresh_token", facts.client_ip)),
        _ => None,
    }
}

fn user_mutation(path: &str, method: &str) -> Option<Target> {
    let id = user_item_id(path)?;
    match method {
        "PATCH" | "PUT" => Some(Target::user_path("user_update", id)),
        "DELETE" => Some(Target::user_path("user_delete", id)),
        _ => None,
    }
}

fn resend(facts: &RequestFacts<'_>, path: &str, method: &str) -> Vec<Target> {
    resend_target(path)
        .filter(|_| method == "POST")
        .map_or_else(Vec::new, |id| {
            vec![
                Target::ip("resend_confirmation", facts.client_ip),
                Target::user_path("resend_confirmation_target", id),
            ]
        })
}

fn authenticated_security(
    facts: &RequestFacts<'_>,
    callers: &Callers,
    path: &str,
    method: &str,
) -> Option<Target> {
    let limiter = match path {
        "/api/2fa/recovery-codes" => "recovery_codes",
        "/api/signout" => "signout",
        "/api/signout/all" => "signout_all",
        _ if is_social_link(path) => "social_link_start",
        _ => return None,
    };
    by_subject(facts, callers, method, limiter)
}

/// The list and the removal of the passkeys of the caller, which PHP did not have. They reuse the
/// limiters of the collection reads (`user_collection`) and of the removal of a way to sign in
/// (`social_unlink`), keyed by the subject of the token.
fn passkey_management(
    facts: &RequestFacts<'_>,
    callers: &Callers,
    path: &str,
    method: &str,
) -> Option<Target> {
    let limiter = match method {
        "GET" | "HEAD" if path == "/api/passkeys" => "user_collection",
        "DELETE" if is_passkey_item(path) => "social_unlink",
        _ => return None,
    };
    let subject = callers.subject(facts);
    Some(Target::subject_or_ip(
        limiter,
        subject.as_deref(),
        facts.client_ip,
    ))
}

fn by_subject(
    facts: &RequestFacts<'_>,
    callers: &Callers,
    method: &str,
    limiter: &'static str,
) -> Option<Target> {
    if method != "POST" {
        return None;
    }
    let subject = callers.subject(facts);
    Some(Target::subject_or_ip(
        limiter,
        subject.as_deref(),
        facts.client_ip,
    ))
}

fn sign_in(facts: &RequestFacts<'_>, path: &str, method: &str) -> Vec<Target> {
    let with_email = matches!(path, SIGNIN | PASSKEY_SIGNIN_OPTIONS);
    if method != "POST" || !(with_email || path == PASSKEY_SIGNIN_COMPLETE) {
        return Vec::new();
    }
    let email = if with_email {
        top_level_email(facts)
    } else {
        None
    };
    let mut targets = vec![Target::ip("signin_ip", facts.client_ip)];
    targets.extend(email.map(|email| Target::email("signin_email", &email)));
    targets
}

async fn sign_in_two_factor(
    facts: &RequestFacts<'_>,
    sessions: &dyn PendingSessions,
    path: &str,
    method: &str,
) -> Vec<Target> {
    if method != "POST" || path != SIGNIN_TWO_FACTOR {
        return Vec::new();
    }
    let mut targets = vec![Target::ip("twofa_verification_ip", facts.client_ip)];
    if let Some(session) = pending_session_id(facts)
        && let Some(user) = sessions
            .user_of(&session)
            .await
            .filter(|user| !user.is_empty())
    {
        targets.push(Target::user("twofa_verification_user", &user));
    }
    targets
}

fn two_factor_setup(
    facts: &RequestFacts<'_>,
    callers: &Callers,
    path: &str,
    method: &str,
) -> Option<Target> {
    let limiter = match path {
        "/api/2fa/setup" => "twofa_setup",
        "/api/2fa/confirm" => "twofa_confirm",
        "/api/2fa/disable" => "twofa_disable",
        _ => return None,
    };
    by_subject(facts, callers, method, limiter)
}

/// The limiter of an avatar upload or removal, which the PHP resolver lists last.
#[must_use]
pub fn avatar(facts: &RequestFacts<'_>, callers: &Callers) -> Option<Target> {
    if !matches!(facts.method().as_str(), "POST" | "DELETE") || !is_avatar(&facts.decoded_path()) {
        return None;
    }
    let subject = callers.subject(facts);
    Some(Target::subject_or_ip(
        "user_avatar",
        subject.as_deref(),
        facts.client_ip,
    ))
}

#[cfg(test)]
mod tests;
