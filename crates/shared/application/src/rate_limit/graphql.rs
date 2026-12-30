//! The limiters of the GraphQL endpoint: one to three targets per throttled mutation of the request.
//!
//! The tables are those of the PHP `ApiRateLimitGraphQlResolver`, with the daily limiter of the
//! sign-up mails on top. A mutation that is in neither
//! table has no limiter of its own and is counted only by the global one.

mod document;
mod parameters;

use super::catalogue::SIGNUP_MAIL_IP;
use super::request::{Callers, PendingSessions, RequestFacts};
use super::target::Target;
use super::text::percent_decode;
pub use document::Invocation;

pub use document::invocations as parse_invocations;
pub(crate) use document::is_unreadable;

const PATH: &str = "/api/graphql";
const SIGN_IN: &str = "signInUser";
const PASSKEY_SIGN_IN_OPTIONS: &str = "passkeySignInOptionsUser";
const RESEND: &str = "resendEmailToUser";
const COMPLETE_TWO_FACTOR: &str = "completeTwoFactorUser";

/// The mutations that the limiters watch.
pub const THROTTLED_MUTATIONS: [&str; 27] = [
    "signInUser",
    "refreshTokenUser",
    "completeTwoFactorUser",
    "confirmPasswordResetUser",
    "signOutUser",
    "signOutAllUser",
    "updateUser",
    "setPasswordUser",
    "confirmEmailChangeUser",
    "cancelEmailChangeUser",
    "removeAvatarUser",
    "unlinkSocialIdentityUser",
    "createUser",
    "passkeySignUpOptionsUser",
    "passkeySignUpCompleteUser",
    "passkeySignInOptionsUser",
    "passkeySignInCompleteUser",
    "passkeyRegistrationOptionsUser",
    "passkeyRegistrationCompleteUser",
    "confirmUser",
    "requestPasswordResetUser",
    "resendEmailToUser",
    "deleteUser",
    "setupTwoFactorUser",
    "confirmTwoFactorUser",
    "disableTwoFactorUser",
    "regenerateRecoveryCodesUser",
];

/// The mutations that order a confirmation mail without a proof of who asks, besides the resend.
const SIGNUP_MAIL: [&str; 2] = ["createUser", "passkeySignUpCompleteUser"];

/// The mutation, and the limiter that counts it per client address.
fn ip_limiter(mutation: &str) -> Option<&'static str> {
    Some(match mutation {
        "passkeySignInCompleteUser" => "signin_ip",
        "refreshTokenUser" => "refresh_token",
        COMPLETE_TWO_FACTOR => "twofa_verification_ip",
        "confirmPasswordResetUser" => "password_reset_confirm",
        "confirmEmailChangeUser" | "cancelEmailChangeUser" | "confirmUser" => "email_confirmation",
        "requestPasswordResetUser" => "password_reset_ip",
        "createUser"
        | "passkeySignUpOptionsUser"
        | "passkeySignUpCompleteUser"
        | "passkeyRegistrationOptionsUser"
        | "passkeyRegistrationCompleteUser" => "registration",
        _ => return None,
    })
}

/// The mutation, and the limiter that counts it per signed-in user.
fn user_limiter(mutation: &str) -> Option<&'static str> {
    Some(match mutation {
        "updateUser" | "setPasswordUser" => "user_update",
        "signOutUser" => "signout",
        "signOutAllUser" => "signout_all",
        "removeAvatarUser" => "user_avatar",
        "unlinkSocialIdentityUser" => "social_unlink",
        "deleteUser" => "user_delete",
        "setupTwoFactorUser" => "twofa_setup",
        "confirmTwoFactorUser" => "twofa_confirm",
        "disableTwoFactorUser" => "twofa_disable",
        "regenerateRecoveryCodesUser" => "recovery_codes",
        _ => return None,
    })
}

/// The mutations of the request when it goes to the GraphQL endpoint.
#[must_use]
pub fn mutations(facts: &RequestFacts<'_>) -> Vec<Invocation> {
    if percent_decode(facts.path) != PATH {
        return Vec::new();
    }
    let Some(parameters) = parameters::resolve(facts) else {
        return Vec::new();
    };
    let Some(query) = parameters.query.as_deref() else {
        return Vec::new();
    };
    document::invocations(
        query,
        parameters.operation_name.as_deref(),
        &parameters.variables,
    )
}

/// The targets of `invocations`, in the order of the fields.
#[must_use]
pub fn targets(
    facts: &RequestFacts<'_>,
    callers: &Callers,
    invocations: &[Invocation],
) -> Vec<Target> {
    invocations
        .iter()
        .flat_map(|invocation| mutation_targets(facts, callers, invocation))
        .collect()
}

fn mutation_targets(
    facts: &RequestFacts<'_>,
    callers: &Callers,
    invocation: &Invocation,
) -> Vec<Target> {
    match invocation.field.as_str() {
        SIGN_IN | PASSKEY_SIGN_IN_OPTIONS => sign_in(facts, invocation),
        RESEND => resend(facts, invocation),
        field => account(facts, callers, field),
    }
}

fn sign_in(facts: &RequestFacts<'_>, invocation: &Invocation) -> Vec<Target> {
    let mut targets = vec![Target::ip("signin_ip", facts.client_ip)];
    let email = invocation
        .text("email")
        .map(|email| email.trim().to_lowercase());
    targets.extend(
        email
            .filter(|email| !email.is_empty())
            .map(|email| Target::email("signin_email", &email)),
    );
    targets
}

fn resend(facts: &RequestFacts<'_>, invocation: &Invocation) -> Vec<Target> {
    let mut targets = vec![Target::ip("resend_confirmation", facts.client_ip)];
    let id = percent_decode(invocation.text("id").unwrap_or_default());
    let path = id.split(['?', '#']).next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    if !last.is_empty() {
        targets.push(Target::user_path("resend_confirmation_target", last));
    }
    targets.push(Target::ip(SIGNUP_MAIL_IP, facts.client_ip));
    targets
}

fn account(facts: &RequestFacts<'_>, callers: &Callers, field: &str) -> Vec<Target> {
    if let Some(limiter) = ip_limiter(field) {
        let mut targets = vec![Target::ip(limiter, facts.client_ip)];
        if SIGNUP_MAIL.contains(&field) {
            targets.push(Target::ip(SIGNUP_MAIL_IP, facts.client_ip));
        }
        return targets;
    }
    user_limiter(field)
        .map(|limiter| {
            let subject = callers.subject(facts);
            Target::subject_or_ip(limiter, subject.as_deref(), facts.client_ip)
        })
        .into_iter()
        .collect()
}

/// Whether [`deferred_targets`] can answer anything: a `completeTwoFactorUser` that names a pending
/// session. When it is false no lookup is needed and none is made.
#[must_use]
pub fn has_deferred_targets(invocations: &[Invocation]) -> bool {
    invocations
        .iter()
        .filter(|invocation| invocation.field == COMPLETE_TWO_FACTOR)
        .any(|invocation| invocation.text("pendingSessionId").is_some())
}

/// The per-user two-factor targets: one for each `completeTwoFactorUser` of the request whose
/// pending session belongs to a user, in the order of the fields.
pub async fn deferred_targets(
    sessions: &dyn PendingSessions,
    invocations: &[Invocation],
) -> Vec<Target> {
    let mut known: Vec<(&str, Option<String>)> = Vec::new();
    let mut targets = Vec::new();
    for session in invocations
        .iter()
        .filter(|invocation| invocation.field == COMPLETE_TWO_FACTOR)
        .filter_map(|invocation| invocation.text("pendingSessionId"))
    {
        let remembered = known.iter().find(|(id, _user)| *id == session);
        let user = if let Some((_id, user)) = remembered {
            user.clone()
        } else {
            let user = sessions
                .user_of(session)
                .await
                .filter(|user| !user.is_empty());
            known.push((session, user.clone()));
            user
        };
        targets.extend(user.map(|user| Target::user("twofa_verification_user", &user)));
    }
    targets
}

#[cfg(test)]
mod tests;
