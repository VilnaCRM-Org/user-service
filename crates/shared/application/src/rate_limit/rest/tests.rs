use std::sync::Arc;

use rstest::rstest;

use super::{
    avatar, endpoint_targets, global_limiter, is_api_path, is_avatar, is_passkey_registration,
    is_social_link, is_users_collection, resend_target, social_limiter, user_item_id,
};
use crate::rate_limit::request::RequestFacts;
use crate::rate_limit::request::{BearerIdentity, Callers, NoPendingSessions, PendingSessions};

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
        match session_id {
            "known" => Some("u-9".to_owned()),
            "blank" => Some(String::new()),
            _ => None,
        }
    }
}

struct Call {
    method: &'static str,
    path: &'static str,
    body: &'static str,
    authorization: &'static str,
}

fn call(method: &'static str, path: &'static str) -> Call {
    Call {
        method,
        path,
        body: "",
        authorization: "",
    }
}

impl Call {
    fn body(mut self, body: &'static str) -> Self {
        self.body = body;
        self
    }

    fn bearer(mut self) -> Self {
        self.authorization = "Bearer good";
        self
    }

    fn facts(&self) -> RequestFacts<'_> {
        RequestFacts {
            method: self.method,
            path: self.path,
            query: "",
            content_type: "application/json",
            authorization: self.authorization,
            auth_cookie: "",
            body: self.body,
            client_ip: "203.0.113.7",
        }
    }
}

async fn named(call: &Call, sessions: &dyn PendingSessions) -> Vec<(&'static str, String)> {
    let callers = Callers::new(Arc::new(Identity));
    endpoint_targets(&call.facts(), &callers, sessions)
        .await
        .into_iter()
        .map(|target| (target.limiter, target.key))
        .collect()
}

fn ip(limiter: &'static str) -> (&'static str, String) {
    (limiter, "ip:203.0.113.7".to_owned())
}

fn user(limiter: &'static str, id: &str) -> (&'static str, String) {
    (limiter, format!("user:{id}"))
}

#[rstest]
#[case("POST", "/api/passkeys/signup/options", "registration")]
#[case("POST", "/api/passkeys/register/complete", "registration")]
#[case("POST", "/api/token", "refresh_token")]
#[case("PATCH", "/api/users/confirm", "email_confirmation")]
#[case("GET", "/api/users", "user_collection")]
#[case("GET", "/api/users.jsonld", "user_collection")]
#[case("HEAD", "/api/users", "user_collection")]
#[case("head", "/api/users.jsonld", "user_collection")]
#[case("POST", "/api/reset-password", "password_reset_ip")]
#[case("POST", "/api/reset-password/confirm", "password_reset_confirm")]
#[case("GET", "/api/auth/social/github", "oauth_social_initiate")]
#[case("HEAD", "/api/auth/social/github", "oauth_social_initiate")]
#[case("GET", "/api/auth/social/github/callback", "oauth_social_callback")]
#[tokio::test]
async fn an_endpoint_has_its_limiter_keyed_by_the_client_address(
    #[case] method: &'static str,
    #[case] path: &'static str,
    #[case] limiter: &'static str,
) {
    assert_eq!(
        named(&call(method, path), &NoPendingSessions).await,
        vec![ip(limiter)]
    );
}

#[rstest]
#[case("POST", "/api/users")]
#[case("POST", "/api/users.json")]
#[case("post", "/api/users")]
#[case("POST", "/api/passkeys/signup/complete")]
#[tokio::test]
async fn a_sign_up_is_also_counted_per_day_and_address(
    #[case] method: &'static str,
    #[case] path: &'static str,
) {
    assert_eq!(
        named(&call(method, path), &NoPendingSessions).await,
        vec![ip("registration"), ip("signup_mail_ip")]
    );
}

#[rstest]
#[case("DELETE", "/api/users")]
#[case("POST", "/api/users/confirm")]
#[case("GET", "/api/token")]
#[case("PATCH", "/api/reset-password")]
#[case("POST", "/api/auth/social/github")]
#[case("GET", "/api/auth/social/a/b/callback")]
#[case("GET", "/api/auth/social/")]
#[case("GET", "/api/users.")]
#[case("GET", "/api/users.a/b")]
#[case("GET", "/health")]
#[case("GET", "/api/users/abc")]
#[case("POST", "/api/passkeys/other/options")]
#[tokio::test]
async fn a_request_that_matches_no_route_has_no_limiter(
    #[case] method: &'static str,
    #[case] path: &'static str,
) {
    assert_eq!(named(&call(method, path), &NoPendingSessions).await, vec![]);
}

#[tokio::test]
async fn a_token_request_is_keyed_by_the_client_of_its_body_or_its_basic_credentials() {
    let by_body = call("POST", "/api/oauth/token").body(r#"{"client_id":"web"}"#);
    let mut by_basic = call("POST", "/api/oauth/token");
    by_basic.authorization = "Basic bW9iaWxlOnNlY3JldA==";
    let anonymous = call("POST", "/api/oauth/token");

    assert_eq!(
        named(&by_body, &NoPendingSessions).await,
        vec![("oauth_token", "client:web".to_owned())]
    );
    assert_eq!(
        named(&by_basic, &NoPendingSessions).await,
        vec![("oauth_token", "client:mobile".to_owned())]
    );
    assert_eq!(
        named(&anonymous, &NoPendingSessions).await,
        vec![("oauth_token", "client:anonymous".to_owned())]
    );
}

#[rstest]
#[case("PATCH", "user_update")]
#[case("PUT", "user_update")]
#[case("DELETE", "user_delete")]
#[tokio::test]
async fn a_change_of_a_user_is_limited_per_user_even_for_an_anonymous_caller(
    #[case] method: &'static str,
    #[case] limiter: &'static str,
) {
    assert_eq!(
        named(&call(method, "/api/users/abc"), &NoPendingSessions).await,
        vec![user(limiter, "abc")]
    );
    assert_eq!(
        named(&call(method, "/api/users/abc.json"), &NoPendingSessions).await,
        vec![user(limiter, "abc")]
    );
}

#[rstest]
#[case("/api/users/batch")]
#[case("/api/users/confirm")]
#[tokio::test]
async fn the_batch_and_confirm_routes_are_no_user_items(#[case] path: &'static str) {
    assert_eq!(
        named(&call("DELETE", path), &NoPendingSessions).await,
        vec![]
    );
}

#[tokio::test]
async fn an_encoded_path_is_matched_decoded() {
    assert_eq!(
        named(&call("DELETE", "/api/users/a%2Db"), &NoPendingSessions).await,
        vec![user("user_delete", "a-b")]
    );
    assert_eq!(
        named(&call("POST", "/api/%72eset-password"), &NoPendingSessions).await,
        vec![ip("password_reset_ip")]
    );
}

#[tokio::test]
async fn a_resend_is_limited_per_address_and_per_target_user() {
    assert_eq!(
        named(
            &call("POST", "/api/users/u-7/resend-confirmation-email"),
            &NoPendingSessions
        )
        .await,
        vec![
            ip("resend_confirmation"),
            user("resend_confirmation_target", "u-7"),
            ip("signup_mail_ip")
        ]
    );
    assert_eq!(
        named(
            &call("GET", "/api/users/u-7/resend-confirmation-email"),
            &NoPendingSessions
        )
        .await,
        vec![]
    );
}

#[rstest]
#[case("/api/2fa/recovery-codes", "recovery_codes")]
#[case("/api/signout", "signout")]
#[case("/api/signout/all", "signout_all")]
#[case("/api/social-identities/github/link", "social_link_start")]
#[case("/api/2fa/setup", "twofa_setup")]
#[case("/api/2fa/confirm", "twofa_confirm")]
#[case("/api/2fa/disable", "twofa_disable")]
#[tokio::test]
async fn the_endpoints_of_a_signed_in_user_are_limited_per_subject_and_only_when_signed_in(
    #[case] path: &'static str,
    #[case] limiter: &'static str,
) {
    assert_eq!(
        named(&call("POST", path).bearer(), &NoPendingSessions).await,
        vec![user(limiter, "u-1")]
    );
    assert_eq!(
        named(&call("POST", path), &NoPendingSessions).await,
        vec![ip(limiter)]
    );
    assert_eq!(
        named(&call("GET", path).bearer(), &NoPendingSessions).await,
        vec![]
    );
}

#[rstest]
#[case("GET", "/api/passkeys", "user_collection")]
#[case("HEAD", "/api/passkeys", "user_collection")]
#[case("DELETE", "/api/passkeys/row-1", "social_unlink")]
#[case("delete", "/api/passkeys/row-1", "social_unlink")]
#[tokio::test]
async fn the_list_and_the_removal_of_passkeys_are_limited_per_subject(
    #[case] method: &'static str,
    #[case] path: &'static str,
    #[case] limiter: &'static str,
) {
    assert_eq!(
        named(&call(method, path).bearer(), &NoPendingSessions).await,
        vec![user(limiter, "u-1")]
    );
    assert_eq!(
        named(&call(method, path), &NoPendingSessions).await,
        vec![ip(limiter)]
    );
}

#[rstest]
#[case("POST", "/api/passkeys")]
#[case("DELETE", "/api/passkeys")]
#[case("DELETE", "/api/passkeys/")]
#[case("DELETE", "/api/passkeys/a/b")]
#[case("GET", "/api/passkeys/row-1")]
#[case("PATCH", "/api/passkeys/row-1")]
#[tokio::test]
async fn the_other_calls_on_the_passkey_paths_are_not_limited_here(
    #[case] method: &'static str,
    #[case] path: &'static str,
) {
    assert_eq!(
        named(&call(method, path).bearer(), &NoPendingSessions).await,
        vec![]
    );
}

const UPPER_PATH: &str = "/api/users/0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D";
const LOWER_PATH: &str = "/api/users/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";
const LOWER_ID: &str = "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";
const UPPER_RESEND: &str =
    "/api/users/0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D/resend-confirmation-email";
const LOWER_RESEND: &str =
    "/api/users/0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d/resend-confirmation-email";

#[tokio::test]
async fn every_spelling_of_a_user_id_keys_the_same_bucket() {
    for (method, limiter) in [("PATCH", "user_update"), ("DELETE", "user_delete")] {
        let upper = named(&call(method, UPPER_PATH), &NoPendingSessions).await;
        let lower = named(&call(method, LOWER_PATH), &NoPendingSessions).await;
        assert_eq!(upper, lower);
        assert_eq!(upper, vec![user(limiter, LOWER_ID)]);
    }
    assert_eq!(
        named(&call("POST", UPPER_RESEND), &NoPendingSessions).await,
        named(&call("POST", LOWER_RESEND), &NoPendingSessions).await
    );
}

#[tokio::test]
async fn a_sign_in_counts_the_top_level_email_that_the_handler_authenticates() {
    let spoofed = call("POST", "/api/signin")
        .body(r#"{"a":{"email":"other@x.io"},"email":"Victim@x.io","password":"p"}"#);
    let nested_only = call("POST", "/api/signin").body(r#"{"a":{"email":"other@x.io"}}"#);

    assert_eq!(
        named(&spoofed, &NoPendingSessions).await,
        vec![
            ip("signin_ip"),
            ("signin_email", "email:victim@x.io".to_owned())
        ]
    );
    assert_eq!(
        named(&nested_only, &NoPendingSessions).await,
        vec![ip("signin_ip")]
    );
}

#[tokio::test]
async fn a_sign_in_is_limited_per_address_and_per_email() {
    let sign_in = call("POST", "/api/signin").body(r#"{"email":" Ada@Example.com "}"#);

    assert_eq!(
        named(&sign_in, &NoPendingSessions).await,
        vec![
            ip("signin_ip"),
            ("signin_email", "email:ada@example.com".to_owned())
        ]
    );
    assert_eq!(
        named(&call("POST", "/api/signin"), &NoPendingSessions).await,
        vec![ip("signin_ip")]
    );
}

#[tokio::test]
async fn the_passkey_options_read_the_email_at_the_top_level_only() {
    let top = call("POST", "/api/passkeys/signin/options").body(r#"{"email":"A@b.c"}"#);
    let nested = call("POST", "/api/passkeys/signin/options").body(r#"{"x":{"email":"A@b.c"}}"#);
    let complete = call("POST", "/api/passkeys/signin/complete").body(r#"{"email":"A@b.c"}"#);

    assert_eq!(
        named(&top, &NoPendingSessions).await,
        vec![ip("signin_ip"), ("signin_email", "email:a@b.c".to_owned())]
    );
    assert_eq!(
        named(&nested, &NoPendingSessions).await,
        vec![ip("signin_ip")]
    );
    assert_eq!(
        named(&complete, &NoPendingSessions).await,
        vec![ip("signin_ip")]
    );
}

#[rstest]
#[case(r#"{"pendingSessionId":"known"}"#, vec![ip("twofa_verification_ip"), user("twofa_verification_user", "u-9")])]
#[case(r#"{"pendingSessionId":"unknown"}"#, vec![ip("twofa_verification_ip")])]
#[case(r#"{"pendingSessionId":"blank"}"#, vec![ip("twofa_verification_ip")])]
#[case("{}", vec![ip("twofa_verification_ip")])]
#[tokio::test]
async fn a_second_factor_is_limited_per_address_and_per_user_of_its_pending_session(
    #[case] body: &'static str,
    #[case] expected: Vec<(&'static str, String)>,
) {
    let request = call("POST", "/api/signin/2fa").body(body);

    assert_eq!(named(&request, &Sessions).await, expected);
}

#[rstest]
#[case("POST")]
#[case("DELETE")]
fn an_avatar_write_is_limited_per_subject(#[case] method: &'static str) {
    let callers = Callers::new(Arc::new(Identity));
    let signed_in = call(method, "/api/users/u-1/avatar").bearer();
    let anonymous = call(method, "/api/users/u-1/avatar");
    let read = call("GET", "/api/users/u-1/avatar").bearer();

    let target = avatar(&signed_in.facts(), &callers).unwrap();

    assert_eq!(
        (target.limiter, target.key.as_str()),
        ("user_avatar", "user:u-1")
    );
    assert_eq!(
        avatar(&anonymous.facts(), &callers).unwrap().key,
        "ip:203.0.113.7"
    );
    assert_eq!(avatar(&read.facts(), &callers), None);
}

#[tokio::test]
async fn the_targets_keep_the_order_of_the_php_resolver() {
    let both = call("POST", "/api/users/u-7/resend-confirmation-email").bearer();

    let found = named(&both, &NoPendingSessions).await;

    assert_eq!(
        found.first().map(|target| target.0),
        Some("resend_confirmation")
    );
}

#[test]
fn the_global_limiter_depends_on_the_caller() {
    assert_eq!(global_limiter(true), "global_api_authenticated");
    assert_eq!(global_limiter(false), "global_api_anonymous");
    assert!(is_api_path("/api/x"));
    assert!(!is_api_path("/api"));
    assert!(!is_api_path("/health"));
}

#[test]
fn the_route_matchers_are_the_php_patterns() {
    assert!(is_users_collection("/api/users"));
    assert!(!is_users_collection("/api/users/"));
    assert!(!is_users_collection("/api/usersx"));
    assert_eq!(user_item_id("/api/users/a.json"), Some("a"));
    assert_eq!(user_item_id("/api/users/a."), None);
    assert_eq!(user_item_id("/api/users/a/b"), None);
    assert_eq!(user_item_id("/api/users/.json"), None);
    assert_eq!(
        resend_target("/api/users/a/resend-confirmation-email"),
        Some("a")
    );
    assert_eq!(resend_target("/api/users//resend-confirmation-email"), None);
    assert_eq!(
        resend_target("/api/users/a/b/resend-confirmation-email"),
        None
    );
    assert!(is_passkey_registration("/api/passkeys/signup/complete"));
    assert!(!is_passkey_registration("/api/passkeys/signup"));
    assert!(is_social_link("/api/social-identities/github/link"));
    assert!(!is_social_link("/api/social-identities//link"));
    assert!(is_avatar("/api/users/a/avatar"));
    assert!(!is_avatar("/api/users//avatar"));
    assert_eq!(
        social_limiter("/api/auth/social/callback"),
        Some("oauth_social_initiate")
    );
    assert_eq!(social_limiter("/api/auth/social/x/y"), None);
}
