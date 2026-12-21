use rstest::rstest;

use super::{decode, resolve, resolve_nested, resolve_top_level};

#[rstest]
#[case(r#"{"email":"a@b.c"}"#, Some("a@b.c"))]
#[case(r#"{"user":{"profile":{"email":"deep@b.c"}}}"#, Some("deep@b.c"))]
#[case(r#"[{"x":1},{"email":"in-list@b.c"}]"#, Some("in-list@b.c"))]
#[case(r#"{"email":"","nested":{"email":"later@b.c"}}"#, Some("later@b.c"))]
#[case(r#"{"email":123,"other":"x"}"#, None)]
#[case("email=a%40b.c&x=1", Some("a@b.c"))]
#[case("  email=form%40b.c  ", Some("form@b.c"))]
#[case("user%5Bemail%5D=nested%40b.c&x=1", Some("nested@b.c"))]
#[case("other=1&email=first%40b.c&email=second%40b.c", Some("first@b.c"))]
#[case("email=", None)]
#[case("123", None)]
#[case("", None)]
fn a_value_is_found_at_any_depth_of_json_or_in_a_form(
    #[case] body: &str,
    #[case] expected: Option<&str>,
) {
    assert_eq!(resolve(body, &["email"]).as_deref(), expected);
}

#[rstest]
#[case(
    r#"{"query":"mutation { signInUser(input: {email: \"gql@b.c\"}) { id } }","email":"body@b.c"}"#,
    Some("gql@b.c")
)]
#[case(
    r#"{"query":"mutation($e: String!) { signInUser(input: {email: $e}) { id } }","variables":{"e":"var@b.c"}}"#,
    Some("var@b.c")
)]
#[case(
    r#"{"query":"mutation { signInUser(input: {newemail: \"x@b.c\"}) { id } }","email":"body@b.c"}"#,
    Some("body@b.c")
)]
#[case(
    r#"{"query":"mutation($e: String!) { s(input: {email: $1x}) }","variables":{"e":"v@b.c"},"email":"body@b.c"}"#,
    Some("body@b.c")
)]
#[case(
    r#"{"query":"mutation { s(email : \"spaced@b.c\") }"}"#,
    Some("spaced@b.c")
)]
#[case(
    r#"{"query":"mutation($e: String) { s(email: $e) }","variables":"no"}"#,
    None
)]
#[case(
    r#"{"query":"mutation($e: String) { s(email: $e) }","variables":{"e":""}}"#,
    None
)]
#[case(
    r#"{"query":"mutation($_e: String!) { s(input: {email: $_e}) }","variables":{"_e":"under@b.c"}}"#,
    Some("under@b.c")
)]
#[case(r#"{"query":"mutation { s(email: \"\") }"}"#, None)]
#[case(r#"{"query":"mutation { s(email: \"unterminated) }"}"#, None)]
#[case(r#"{"query":"mutation { s(email: 5) }"}"#, None)]
fn a_graphql_argument_in_the_query_member_comes_first(
    #[case] body: &str,
    #[case] expected: Option<&str>,
) {
    assert_eq!(resolve(body, &["email"]).as_deref(), expected);
}

#[test]
fn the_top_level_is_searched_by_key_order_and_only_there() {
    let keys = ["pendingSessionId", "pending_session_id"];

    assert_eq!(
        resolve_top_level(
            r#"{"pending_session_id":"b","pendingSessionId":"a"}"#,
            &keys
        )
        .as_deref(),
        Some("a")
    );
    assert_eq!(
        resolve_top_level(r#"{"x":{"pendingSessionId":"a"}}"#, &keys),
        None
    );
    assert_eq!(
        resolve_top_level("pending_session_id=s1", &keys).as_deref(),
        Some("s1")
    );
    assert_eq!(
        resolve_top_level("x=1&pending_session_id=s1", &keys).as_deref(),
        Some("s1")
    );
    assert_eq!(
        resolve_top_level("pendingSessionId=&pending_session_id=s2", &keys).as_deref(),
        Some("s2")
    );
}

#[test]
fn a_nested_object_is_read_at_its_path() {
    let body = r#"{"variables":{"input":{"pendingSessionId":"p1"}}}"#;

    assert_eq!(
        resolve_nested(body, &["variables", "input"], &["pendingSessionId"]).as_deref(),
        Some("p1")
    );
    assert_eq!(
        resolve_nested(body, &["variables", "none"], &["pendingSessionId"]),
        None
    );
    assert_eq!(resolve_nested("not json", &["variables"], &["x"]), None);
}

#[test]
fn only_an_object_or_an_array_is_a_json_payload() {
    assert!(decode(r#" {"a":1} "#).is_some());
    assert!(decode("[1]").is_some());
    assert!(decode("5").is_none());
    assert!(decode("\"x\"").is_none());
    assert!(decode("").is_none());
}
