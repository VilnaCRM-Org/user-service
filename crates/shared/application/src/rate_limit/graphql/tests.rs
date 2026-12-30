use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rstest::rstest;

use super::{
    THROTTLED_MUTATIONS, deferred_targets, has_deferred_targets, ip_limiter, mutations, targets,
    user_limiter,
};
use crate::rate_limit::request::{BearerIdentity, Callers, PendingSessions, RequestFacts};

#[derive(Debug)]
struct Identity;

impl BearerIdentity for Identity {
    fn subject(&self, token: &str) -> Option<String> {
        (token == "good").then(|| "u-1".to_owned())
    }
}

#[derive(Debug, Default)]
struct Sessions {
    lookups: AtomicUsize,
}

#[async_trait::async_trait]
impl PendingSessions for Sessions {
    async fn user_of(&self, session_id: &str) -> Option<String> {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        match session_id {
            "s1" => Some("u-9".to_owned()),
            "blank" => Some(String::new()),
            _ => None,
        }
    }
}

fn facts<'a>(body: &'a str, authorization: &'a str) -> RequestFacts<'a> {
    RequestFacts {
        method: "POST",
        path: "/api/graphql",
        query: "",
        content_type: "application/json",
        authorization,
        auth_cookie: "",
        body,
        client_ip: "203.0.113.7",
    }
}

fn body(query: &str) -> String {
    serde_json::json!({ "query": query }).to_string()
}

fn named(body: &str, authorization: &str) -> Vec<(&'static str, String)> {
    let request = facts(body, authorization);
    let callers = Callers::new(Arc::new(Identity));
    targets(&request, &callers, &mutations(&request))
        .into_iter()
        .map(|target| (target.limiter, target.key))
        .collect()
}

fn ip(limiter: &'static str) -> (&'static str, String) {
    (limiter, "ip:203.0.113.7".to_owned())
}

#[rstest]
#[case("passkeySignInCompleteUser", "signin_ip")]
#[case("refreshTokenUser", "refresh_token")]
#[case("completeTwoFactorUser", "twofa_verification_ip")]
#[case("confirmPasswordResetUser", "password_reset_confirm")]
#[case("confirmEmailChangeUser", "email_confirmation")]
#[case("cancelEmailChangeUser", "email_confirmation")]
#[case("confirmUser", "email_confirmation")]
#[case("requestPasswordResetUser", "password_reset_ip")]
#[case("passkeySignUpOptionsUser", "registration")]
#[case("passkeyRegistrationOptionsUser", "registration")]
#[case("passkeyRegistrationCompleteUser", "registration")]
fn an_anonymous_mutation_is_limited_per_address(
    #[case] mutation: &str,
    #[case] limiter: &'static str,
) {
    let found = named(
        &body(&format!("mutation {{ {mutation}(input: {{}}) {{ id }} }}")),
        "",
    );

    assert_eq!(found, vec![ip(limiter)]);
}

#[rstest]
#[case("createUser")]
#[case("passkeySignUpCompleteUser")]
fn a_sign_up_is_also_counted_per_day_and_address(#[case] mutation: &str) {
    let found = named(
        &body(&format!("mutation {{ {mutation}(input: {{}}) {{ id }} }}")),
        "",
    );

    assert_eq!(found, vec![ip("registration"), ip("signup_mail_ip")]);
}

#[rstest]
#[case("updateUser", "user_update")]
#[case("setPasswordUser", "user_update")]
#[case("signOutUser", "signout")]
#[case("signOutAllUser", "signout_all")]
#[case("removeAvatarUser", "user_avatar")]
#[case("unlinkSocialIdentityUser", "social_unlink")]
#[case("deleteUser", "user_delete")]
#[case("setupTwoFactorUser", "twofa_setup")]
#[case("confirmTwoFactorUser", "twofa_confirm")]
#[case("disableTwoFactorUser", "twofa_disable")]
#[case("regenerateRecoveryCodesUser", "recovery_codes")]
fn a_mutation_of_a_signed_in_user_is_limited_per_subject_else_per_address(
    #[case] mutation: &str,
    #[case] limiter: &'static str,
) {
    let request = body(&format!("mutation {{ {mutation}(input: {{}}) {{ id }} }}"));

    let signed_in = named(&request, "Bearer good");

    assert_eq!(signed_in.len(), 1);
    assert_eq!(signed_in[0].0, limiter);
    assert_eq!(signed_in[0].1, "user:u-1");
    assert_eq!(named(&request, ""), vec![ip(limiter)]);
}

#[test]
fn every_throttled_mutation_has_a_limiter() {
    for mutation in THROTTLED_MUTATIONS {
        let special = matches!(
            mutation,
            "signInUser" | "passkeySignInOptionsUser" | "resendEmailToUser"
        );
        assert!(
            special || ip_limiter(mutation).is_some() != user_limiter(mutation).is_some(),
            "{mutation}"
        );
    }
    assert_eq!(THROTTLED_MUTATIONS.len(), 27);
}

#[rstest]
#[case("signInUser")]
#[case("passkeySignInOptionsUser")]
fn a_sign_in_is_limited_per_address_and_per_email(#[case] mutation: &str) {
    let request = body(&format!(
        "mutation {{ {mutation}(input: {{email: \"  Ada@Example.com \"}}) {{ id }} }}"
    ));

    assert_eq!(
        named(&request, ""),
        vec![
            ip("signin_ip"),
            ("signin_email", "email:ada@example.com".to_owned())
        ]
    );
}

#[test]
fn a_sign_in_without_an_email_is_limited_per_address_only() {
    let blank = body("mutation { signInUser(input: {email: \"   \"}) { id } }");
    let missing = body("mutation { signInUser(input: {}) { id } }");

    assert_eq!(named(&blank, ""), vec![ip("signin_ip")]);
    assert_eq!(named(&missing, ""), vec![ip("signin_ip")]);
}

#[rstest]
#[case("u-7", Some("u-7"))]
#[case("/api/users/u-7", Some("u-7"))]
#[case("/api/users/u%2D7?x=1/y", Some("u-7"))]
#[case("/api/users/u-7#frag/ment", Some("u-7"))]
#[case("/api/users/u-7/", None)]
#[case("", None)]
fn a_resend_is_limited_per_address_and_per_target_user_of_the_id(
    #[case] id: &str,
    #[case] target: Option<&str>,
) {
    let request = body(&format!(
        "mutation {{ resendEmailToUser(input: {{id: \"{id}\"}}) {{ id }} }}"
    ));

    let mut expected = vec![ip("resend_confirmation")];
    expected.extend(target.map(|id| ("resend_confirmation_target", format!("user:{id}"))));
    expected.push(ip("signup_mail_ip"));
    assert_eq!(named(&request, ""), expected);
}

#[test]
fn several_mutations_of_one_request_are_limited_each() {
    let request = body(
        "mutation { a: createUser(input: {}) { id } b: createUser(input: {}) { id } \
         c: confirmUser(input: {}) { id } }",
    );

    assert_eq!(
        named(&request, ""),
        vec![
            ip("registration"),
            ip("signup_mail_ip"),
            ip("registration"),
            ip("signup_mail_ip"),
            ip("email_confirmation")
        ]
    );
}

#[test]
fn a_query_a_foreign_mutation_and_another_path_have_no_targets() {
    let query = body("query { signInUser(input: {}) { id } }");
    let unknown = body("mutation { somethingElse(input: {}) { id } }");
    let mut elsewhere = facts(&query, "");
    elsewhere.path = "/api/other";
    let mutation = body("mutation { createUser(input: {}) { id } }");
    let mut other_path = facts(&mutation, "");
    other_path.path = "/api/other";

    assert_eq!(named(&query, ""), vec![]);
    assert_eq!(named(&unknown, ""), vec![]);
    assert_eq!(mutations(&elsewhere), vec![]);
    assert_eq!(mutations(&other_path), vec![]);
}

#[test]
fn an_encoded_graphql_path_is_still_the_graphql_endpoint() {
    let mutation = body("mutation { createUser(input: {}) { id } }");
    let mut request = facts(&mutation, "");
    request.path = "/api/%67raphql";

    assert_eq!(mutations(&request).len(), 1);
}

#[test]
fn a_request_without_a_query_has_no_mutations() {
    let mut request = facts("{}", "");
    request.content_type = "text/plain";

    assert_eq!(mutations(&request), vec![]);
    request.body = "--x";
    request.content_type = "multipart/form-data";
    assert_eq!(mutations(&request), vec![]);
}

#[tokio::test]
async fn the_deferred_targets_follow_the_pending_sessions_of_the_two_factor_mutations() {
    let sessions = Sessions::default();
    let request = body(
        "mutation { a: completeTwoFactorUser(input: {pendingSessionId: \"s1\"}) { id } \
         b: completeTwoFactorUser(input: {pendingSessionId: \"s1\"}) { id } \
         c: completeTwoFactorUser(input: {pendingSessionId: \"nobody\"}) { id } \
         d: completeTwoFactorUser(input: {pendingSessionId: \"blank\"}) { id } \
         e: completeTwoFactorUser(input: {}) { id } \
         f: signInUser(input: {pendingSessionId: \"s1\"}) { id } }",
    );
    let found = mutations(&facts(&request, ""));

    let deferred = deferred_targets(&sessions, &found).await;

    let keys: Vec<_> = deferred
        .iter()
        .map(|target| (target.limiter, target.key.as_str()))
        .collect();
    assert_eq!(
        keys,
        vec![
            ("twofa_verification_user", "user:u-9"),
            ("twofa_verification_user", "user:u-9"),
        ]
    );
    assert_eq!(sessions.lookups.load(Ordering::SeqCst), 3);
}

#[test]
fn only_a_two_factor_mutation_with_a_pending_session_waits_for_a_lookup() {
    let waits = |query: &str| {
        let request = body(query);
        has_deferred_targets(&mutations(&facts(&request, "")))
    };

    assert!(waits(
        "mutation { a: completeTwoFactorUser(input: {pendingSessionId: \"s1\"}) { id } }"
    ));
    assert!(!waits(
        "mutation { a: completeTwoFactorUser(input: {}) { id } }"
    ));
    assert!(!waits(
        "mutation { f: signInUser(input: {pendingSessionId: \"s1\"}) { id } }"
    ));
    assert!(!waits("query { me { id } }"));
}
