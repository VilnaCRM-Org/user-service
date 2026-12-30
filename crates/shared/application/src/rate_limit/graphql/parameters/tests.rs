use async_graphql::Value;
use rstest::rstest;

use super::{Parameters, resolve};
use crate::rate_limit::request::RequestFacts;

fn facts<'a>(
    method: &'a str,
    content_type: &'a str,
    query: &'a str,
    body: &'a str,
) -> RequestFacts<'a> {
    RequestFacts {
        method,
        path: "/api/graphql",
        query,
        content_type,
        authorization: "",
        auth_cookie: "",
        body,
        client_ip: "203.0.113.7",
    }
}

fn parameters(query: Option<&str>, name: Option<&str>) -> Parameters {
    Parameters {
        query: query.map(str::to_owned),
        variables: std::collections::BTreeMap::new(),
        operation_name: name.map(str::to_owned),
    }
}

#[test]
fn a_get_request_reads_only_the_url() {
    let found = resolve(&facts(
        "GET",
        "application/json",
        "query=mutation%7Ba%7D&variables=%7B%22x%22%3A%22y%22%7D&operationName=Op",
        r#"{"query":"ignored"}"#,
    ))
    .unwrap();

    assert_eq!(found.query.as_deref(), Some("mutation{a}"));
    assert_eq!(found.operation_name.as_deref(), Some("Op"));
    assert_eq!(
        found.variables.get("x"),
        Some(&Value::String("y".to_owned()))
    );
}

#[test]
fn a_graphql_body_is_the_query_and_the_url_keeps_the_rest() {
    let found = resolve(&facts(
        "POST",
        "application/graphql; charset=utf-8",
        "operationName=Op",
        "mutation { a }",
    ))
    .unwrap();

    assert_eq!(found, parameters(Some("mutation { a }"), Some("Op")));
}

/// The handler reads a JSON body and never the URL, so a URL member must not change what is counted.
#[rstest]
#[case::left_out(r#"{"query":"fromjson"}"#, Some("fromjson"))]
#[case::null(
    r#"{"query":"fromjson","operationName":null,"variables":null}"#,
    Some("fromjson")
)]
#[case::no_text(r#"{"query":5,"operationName":7}"#, None)]
#[case::null_query(r#"{"query":null}"#, None)]
#[case::list("[1]", None)]
fn a_json_body_is_read_without_the_url(#[case] body: &str, #[case] query: Option<&str>) {
    let found = resolve(&facts(
        "POST",
        "application/json",
        "query=fromurl&operationName=Url&variables=%7B%22x%22%3A%22y%22%7D",
        body,
    ))
    .unwrap();

    assert_eq!(found, parameters(query, None));
}

#[test]
fn a_json_body_carries_every_member() {
    let found = resolve(&facts(
        "POST",
        "application/json",
        "operationName=Url",
        r#"{"query":"fromjson","operationName":"Op","variables":{"a":"b"}}"#,
    ))
    .unwrap();

    assert_eq!(found.operation_name.as_deref(), Some("Op"));
    assert_eq!(
        found.variables.get("a"),
        Some(&Value::String("b".to_owned()))
    );
}

#[test]
fn variables_may_be_a_json_text_and_anything_else_is_none() {
    let text = resolve(&facts(
        "POST",
        "application/json",
        "",
        r#"{"variables":"{\"a\":\"b\"}"}"#,
    ))
    .unwrap();
    let junk = resolve(&facts(
        "POST",
        "application/json",
        "",
        r#"{"variables":"nope"}"#,
    ))
    .unwrap();
    let number = resolve(&facts("POST", "application/json", "", r#"{"variables":7}"#)).unwrap();

    assert_eq!(
        text.variables.get("a"),
        Some(&Value::String("b".to_owned()))
    );
    assert!(junk.variables.is_empty());
    assert!(number.variables.is_empty());
}

#[rstest]
#[case("application/x-www-form-urlencoded", "other=1")]
#[case("application/x-www-form-urlencoded", "operations=not+json")]
#[case("multipart/form-data; boundary=x", "--x")]
fn a_body_that_cannot_carry_an_operation_leaves_nothing_to_inspect(
    #[case] content_type: &str,
    #[case] body: &str,
) {
    assert_eq!(
        resolve(&facts("POST", content_type, "query=ignored", body)),
        None
    );
}

#[test]
fn a_form_body_carries_the_operation_in_its_operations_field() {
    let found = resolve(&facts(
        "POST",
        "application/x-www-form-urlencoded",
        "",
        "operations=%7B%22query%22%3A%22mutation%7Ba%7D%22%7D",
    ))
    .unwrap();

    assert_eq!(found.query.as_deref(), Some("mutation{a}"));
}

#[test]
fn another_content_type_reads_the_url() {
    let found = resolve(&facts("POST", "text/plain", "query=fromurl", "mutation{b}")).unwrap();

    assert_eq!(found.query.as_deref(), Some("fromurl"));
}

/// The handler takes some types for JSON that do not look like it (`application/json+x`), so the
/// type does not matter.
#[rstest]
#[case("application/json")]
#[case("application/vnd.api+json")]
#[case("application/json+x")]
#[case("Application/LD+JSON; charset=utf-8")]
#[case("text/plain")]
#[case("application/graphql")]
#[case("multipart/form-data; boundary=x")]
#[case("")]
fn a_json_body_is_read_whatever_its_type(#[case] content_type: &str) {
    let found = resolve(&facts(
        "POST",
        content_type,
        "query=fromurl",
        r#"{"query":"mutation { a }"}"#,
    ))
    .unwrap();

    assert_eq!(found.query.as_deref(), Some("mutation { a }"));
}
