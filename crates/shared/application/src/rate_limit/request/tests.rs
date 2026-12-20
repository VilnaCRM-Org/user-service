use std::sync::Arc;

use rstest::rstest;

use super::{
    BearerIdentity, Callers, NoIdentity, NoPendingSessions, PendingSessions as _, RequestFacts,
    bearer_token, client_id, pending_session_id, top_level_email,
};

#[derive(Debug)]
struct Known;

impl BearerIdentity for Known {
    fn subject(&self, token: &str) -> Option<String> {
        match token {
            "good" => Some("user-1".to_owned()),
            "empty-subject" => Some(String::new()),
            _ => None,
        }
    }
}

fn facts<'a>() -> RequestFacts<'a> {
    RequestFacts {
        method: "post",
        path: "/api/signin",
        query: "",
        content_type: "application/json",
        authorization: "",
        auth_cookie: "",
        body: "",
        client_ip: "203.0.113.7",
    }
}

#[rstest]
#[case("Bearer abc", Some("abc"))]
#[case("bearer   abc def", Some("abc"))]
#[case("BEARER\tabc", Some("abc"))]
#[case("Bearerabc", None)]
#[case("Bearer ", None)]
#[case("Basic abc", None)]
#[case("Bear", None)]
#[case("", None)]
fn a_bearer_token_follows_the_keyword_and_white_space(
    #[case] header: &str,
    #[case] expected: Option<&str>,
) {
    assert_eq!(bearer_token(header), expected);
}

#[test]
fn the_method_is_upper_case_and_the_path_is_decoded() {
    let mut request = facts();
    request.path = "/api/users/a%2Fb";

    assert_eq!(request.method(), "POST");
    assert_eq!(request.decoded_path(), "/api/users/a/b");
}

#[rstest]
#[case("Bearer good", "", Some("user-1"))]
#[case("", "good", Some("user-1"))]
#[case("Bearer bad", "good", None)]
#[case("Bearer empty-subject", "", None)]
#[case("", "", None)]
fn the_subject_is_that_of_a_valid_token_from_the_header_or_else_the_cookie(
    #[case] authorization: &str,
    #[case] cookie: &str,
    #[case] expected: Option<&str>,
) {
    let callers = Callers::new(Arc::new(Known));
    let mut request = facts();
    request.authorization = authorization;
    request.auth_cookie = cookie;

    assert_eq!(callers.subject(&request).as_deref(), expected);
    assert_eq!(callers.is_authenticated(&request), expected.is_some());
}

#[test]
fn without_an_identity_check_everybody_is_anonymous() {
    let callers = Callers::new(Arc::new(NoIdentity));
    let mut request = facts();
    request.authorization = "Bearer good";

    assert!(!callers.is_authenticated(&request));
    assert_eq!(NoIdentity.subject("good"), None);
}

#[tokio::test]
async fn without_pending_sessions_no_user_is_known() {
    assert_eq!(NoPendingSessions.user_of("any").await, None);
}

#[rstest]
#[case(r#"{"client_id":"web"}"#, "", "web")]
#[case("client_id=form", "", "form")]
#[case("", "Basic d2ViOnNlY3JldA==", "web")]
#[case("", "Basic d2Vi", "anonymous")]
#[case("", "basic d2ViOnNlY3JldA==", "web")]
#[case(r#"{"nested":{"client_id":"evil"}}"#, "Basic d2ViOnNlY3JldA==", "web")]
#[case(r#"{"nested":{"client_id":"evil"},"client_id":" top "}"#, "", "top")]
#[case(r#"{"client_id":"  "}"#, "Basic d2ViOnNlY3JldA==", "web")]
#[case("a[client_id]=evil&client_id=real", "", "real")]
#[case("", "Basic Og==", "anonymous")]
#[case("", "Basic !!!", "anonymous")]
#[case("", "Basic ", "anonymous")]
#[case("", "Bearer x", "anonymous")]
#[case(r#"{"client_id":"body"}"#, "Basic d2ViOnNlY3JldA==", "body")]
#[case("", "", "anonymous")]
fn the_client_comes_from_the_body_then_from_basic_credentials(
    #[case] body: &str,
    #[case] authorization: &str,
    #[case] expected: &str,
) {
    let mut request = facts();
    request.body = body;
    request.authorization = authorization;

    assert_eq!(client_id(&request), expected);
}

#[test]
fn the_sign_in_email_is_trimmed_and_lower_cased() {
    let mut request = facts();
    request.body = r#"{"data":{"email":"  Ada@Example.COM "}}"#;

    assert_eq!(top_level_email(&request), None);

    request.body = r#"{"email":" Top@Example.com"}"#;
    assert_eq!(
        top_level_email(&request).as_deref(),
        Some("top@example.com")
    );
}

#[rstest]
#[case(r#"{"pendingSessionId":"a"}"#, Some("a"))]
#[case(r#"{"pending_session_id":"b"}"#, Some("b"))]
#[case(r#"{"variables":{"input":{"pendingSessionId":"c"}}}"#, Some("c"))]
#[case(r#"{"variables":{"input":{"other":"c"}}}"#, None)]
#[case("pending_session_id=d", Some("d"))]
fn the_pending_session_is_at_the_top_level_or_in_the_variables_input(
    #[case] body: &str,
    #[case] expected: Option<&str>,
) {
    let mut request = facts();
    request.body = body;

    assert_eq!(pending_session_id(&request).as_deref(), expected);
}
