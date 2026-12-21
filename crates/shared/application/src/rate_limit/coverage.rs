//! The parity of the two interfaces: a `GraphQL` mutation whose REST twin has a limiter counts the
//! same limiters with the same keys, so that no endpoint can be brute-forced through the other
//! protocol.
//!
//! [`TWINS`] lists every such pair. A throttled mutation that is in neither [`TWINS`] nor
//! [`WITHOUT_REST_LIMITER`] fails the test that lists them, and a mutation whose arm is removed from
//! the `GraphQL` tables fails the test that compares the pair.

use std::sync::Arc;

use serde_json::json;

use super::graphql::{self, THROTTLED_MUTATIONS};
use super::request::{BearerIdentity, Callers, PendingSessions, RequestFacts};
use super::rest;

#[derive(Debug)]
struct Identity;

impl BearerIdentity for Identity {
    fn subject(&self, token: &str) -> Option<String> {
        (token == "good").then(|| "u-1".to_owned())
    }
}

#[derive(Debug)]
struct Sessions;

#[async_trait::async_trait]
impl PendingSessions for Sessions {
    async fn user_of(&self, session_id: &str) -> Option<String> {
        (session_id == "s1").then(|| "u-9".to_owned())
    }
}

/// A REST request and the mutation that does the same through `GraphQL`.
struct Twin {
    method: &'static str,
    path: &'static str,
    /// The JSON body of the REST request.
    body: &'static str,
    mutation: &'static str,
    /// The `input` of the mutation, as `GraphQL` text.
    input: &'static str,
}

macro_rules! twin {
    ($method:literal, $path:literal, $body:literal, $mutation:literal, $input:literal $(,)?) => {
        Twin {
            method: $method,
            path: $path,
            body: $body,
            mutation: $mutation,
            input: $input,
        }
    };
}

/// Every mutation whose REST twin has a limiter.
const TWINS: [Twin; 24] = [
    twin!("POST", "/api/users", "{}", "createUser", ""),
    twin!("POST", "/api/token", "{}", "refreshTokenUser", ""),
    twin!("PATCH", "/api/users/confirm", "{}", "confirmUser", ""),
    twin!("PATCH", "/api/users/u-1", "{}", "updateUser", ""),
    twin!("DELETE", "/api/users/u-1", "", "deleteUser", ""),
    twin!(
        "POST",
        "/api/users/u-5/resend-confirmation-email",
        "{}",
        "resendEmailToUser",
        r#"id: "/api/users/u-5""#,
    ),
    twin!(
        "POST",
        "/api/signin",
        r#"{"email":"A@b.c","password":"x"}"#,
        "signInUser",
        r#"email: "A@b.c", password: "x""#,
    ),
    twin!(
        "POST",
        "/api/signin/2fa",
        r#"{"pendingSessionId":"s1","twoFactorCode":"1"}"#,
        "completeTwoFactorUser",
        r#"pendingSessionId: "s1", twoFactorCode: "1""#,
    ),
    twin!("POST", "/api/2fa/setup", "", "setupTwoFactorUser", ""),
    twin!("POST", "/api/2fa/confirm", "{}", "confirmTwoFactorUser", ""),
    twin!("POST", "/api/2fa/disable", "{}", "disableTwoFactorUser", ""),
    twin!(
        "POST",
        "/api/2fa/recovery-codes",
        "",
        "regenerateRecoveryCodesUser",
        "",
    ),
    twin!("POST", "/api/signout", "", "signOutUser", ""),
    twin!("POST", "/api/signout/all", "", "signOutAllUser", ""),
    twin!(
        "POST",
        "/api/reset-password",
        "{}",
        "requestPasswordResetUser",
        ""
    ),
    twin!(
        "POST",
        "/api/reset-password/confirm",
        "{}",
        "confirmPasswordResetUser",
        "",
    ),
    twin!(
        "POST",
        "/api/passkeys/signup/options",
        "{}",
        "passkeySignUpOptionsUser",
        "",
    ),
    twin!(
        "POST",
        "/api/passkeys/signup/complete",
        "{}",
        "passkeySignUpCompleteUser",
        "",
    ),
    twin!(
        "POST",
        "/api/passkeys/register/options",
        "{}",
        "passkeyRegistrationOptionsUser",
        "",
    ),
    twin!(
        "POST",
        "/api/passkeys/register/complete",
        "{}",
        "passkeyRegistrationCompleteUser",
        "",
    ),
    twin!(
        "POST",
        "/api/passkeys/signin/options",
        r#"{"email":"A@b.c"}"#,
        "passkeySignInOptionsUser",
        r#"email: "A@b.c""#,
    ),
    twin!(
        "POST",
        "/api/passkeys/signin/complete",
        "{}",
        "passkeySignInCompleteUser",
        "",
    ),
    twin!(
        "DELETE",
        "/api/users/u-1/avatar",
        "",
        "removeAvatarUser",
        ""
    ),
    twin!("PATCH", "/api/users/u-1", "{}", "setPasswordUser", ""),
];

/// The throttled mutations whose REST twin is counted by no limiter of the gate: the REST route is
/// limited inside its handler, or has none.
const WITHOUT_REST_LIMITER: [&str; 3] = [
    "confirmEmailChangeUser",
    "cancelEmailChangeUser",
    "unlinkSocialIdentityUser",
];

type Counted = Vec<(&'static str, String)>;

/// The limiters and keys that the REST request counts.
async fn counted_by_rest(twin: &Twin) -> Counted {
    let facts = RequestFacts {
        method: twin.method,
        path: twin.path,
        query: "",
        content_type: "application/json",
        authorization: "Bearer good",
        auth_cookie: "",
        body: twin.body,
        client_ip: "203.0.113.7",
    };
    let callers = Callers::new(Arc::new(Identity));
    let mut targets = rest::endpoint_targets(&facts, &callers, &Sessions).await;
    targets.extend(rest::avatar(&facts, &callers));
    sorted(targets)
}

/// The limiters and keys that the mutation counts.
async fn counted_by_graphql(mutation: &str, input: &str) -> Counted {
    let query = format!("mutation {{ {mutation}(input: {{ {input} }}) {{ user {{ id }} }} }}");
    let body = json!({ "query": query }).to_string();
    let facts = RequestFacts {
        method: "POST",
        path: "/api/graphql",
        query: "",
        content_type: "application/json",
        authorization: "Bearer good",
        auth_cookie: "",
        body: &body,
        client_ip: "203.0.113.7",
    };
    let callers = Callers::new(Arc::new(Identity));
    let invocations = graphql::mutations(&facts);
    let mut targets = graphql::targets(&facts, &callers, &invocations);
    targets.extend(graphql::deferred_targets(&Sessions, &invocations).await);
    sorted(targets)
}

fn sorted(targets: Vec<super::Target>) -> Counted {
    let mut counted: Counted = targets
        .into_iter()
        .map(|target| (target.limiter, target.key))
        .collect();
    counted.sort();
    counted
}

#[tokio::test]
async fn every_mutation_counts_the_limiters_of_its_rest_twin() {
    for twin in &TWINS {
        let rest = counted_by_rest(twin).await;
        let graphql = counted_by_graphql(twin.mutation, twin.input).await;

        assert!(
            !rest.is_empty(),
            "{} {} has no limiter",
            twin.method,
            twin.path
        );
        assert_eq!(
            graphql, rest,
            "{} counts other limiters than {} {}",
            twin.mutation, twin.method, twin.path
        );
    }
}

#[tokio::test]
async fn a_mutation_that_lost_its_arm_is_found() {
    let signout = &TWINS[12];
    let rest = counted_by_rest(signout).await;

    let removed = counted_by_graphql("signOutUserRemoved", "").await;

    assert_eq!(signout.mutation, "signOutUser");
    assert_ne!(removed, rest);
    assert_eq!(removed.len(), 0);
}

#[test]
fn every_throttled_mutation_is_paired_or_declared_without_a_twin() {
    for mutation in THROTTLED_MUTATIONS {
        let paired = TWINS.iter().any(|twin| twin.mutation == mutation);
        let declared = WITHOUT_REST_LIMITER.contains(&mutation);

        assert!(
            paired ^ declared,
            "{mutation} must be in exactly one of TWINS and WITHOUT_REST_LIMITER"
        );
    }
}

#[test]
fn every_pair_names_a_throttled_mutation() {
    for twin in &TWINS {
        assert!(
            THROTTLED_MUTATIONS.contains(&twin.mutation),
            "{} is not a throttled mutation",
            twin.mutation
        );
    }
}
