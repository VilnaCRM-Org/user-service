use std::time::Duration;

use rstest::rstest;
use serde_json::json;

use super::{CODE, MESSAGE, form_violations, in_text, json_may_have_nul, json_violations};

fn paths(body: &str) -> Vec<String> {
    json_violations(body.as_bytes())
        .into_iter()
        .map(|violation| violation.property_path)
        .collect()
}

#[rstest]
#[case(r#"{"a":"x\u0000y"}"#, true)]
#[case(r#"{"a":"x\\u0000y"}"#, false)]
#[case(r#"{"a":"x\\\u0000y"}"#, true)]
#[case(r#"{"a":"x\u0001y"}"#, false)]
#[case(r#"{"a":"tab\there \\"}"#, false)]
#[case(r#"{"a":"x\u000"}"#, false)]
#[case(r#"{"a":"trailing\"#, false)]
#[case("", false)]
fn the_prefilter_finds_only_the_escape_of_u0000(#[case] body: &str, #[case] expected: bool) {
    assert_eq!(json_may_have_nul(body.as_bytes()), expected);
}

#[test]
fn a_violation_carries_the_catalogue_key_and_the_code() {
    let [violation] = json_violations(br#"{"initials":"a\u0000"}"#)
        .try_into()
        .unwrap();

    assert_eq!(violation.property_path, "initials");
    assert_eq!(violation.message, MESSAGE);
    assert_eq!(violation.code.as_deref(), Some(CODE));
}

#[rstest]
#[case(r#""a\u0000""#, vec![""])]
#[case(r#"{"a":{"b":"x\u0000"}}"#, vec!["a.b"])]
#[case(r#"{"list":["ok","x\u0000"]}"#, vec!["list[1]"])]
#[case(r#"{"a\u0000b":"ok"}"#, vec![""])]
#[case(r#"{"a":{"k\u0000":1}}"#, vec!["a"])]
#[case(r#"{"a":"\u0000","b":"\u0000"}"#, vec!["a", "b"])]
#[case(r#"{"a":"fine","n":1,"t":true,"z":null}"#, vec![])]
fn every_string_with_a_nul_gets_its_path(#[case] body: &str, #[case] expected: Vec<&str>) {
    assert_eq!(paths(body), expected);
}

#[test]
fn a_body_that_is_no_json_has_no_violation() {
    assert_eq!(json_violations(br#"{"a":"\u0000"#).len(), 0);
    assert_eq!(json_violations(b"").len(), 0);
}

#[test]
fn text_is_checked_for_the_character() {
    assert!(in_text("a\0b"));
    assert!(!in_text("ab"));
}

#[rstest]
#[case("code=a%00b&state=c", vec!["code"])]
#[case("a%00b=1", vec!["ab"])]
#[case("x=1&y=%00&z=%00", vec!["y", "z"])]
#[case("page=3&sort=name", vec![])]
#[case("%0", vec![])]
#[case("", vec![])]
fn a_form_parameter_with_a_nul_is_found_by_its_decoded_name(
    #[case] text: &str,
    #[case] expected: Vec<&str>,
) {
    let found: Vec<String> = form_violations(text)
        .into_iter()
        .map(|violation| violation.property_path)
        .collect();

    assert_eq!(found, expected);
}

#[test]
fn the_value_walk_agrees_with_the_body_walk() {
    let value = json!({"a": ["\u{0}"]});

    assert_eq!(super::value_violations(&value)[0].property_path, "a[0]");
}

#[rstest]
#[case(r#"{ a(x: "A\u0000B") }"#, true)]
#[case(r#"{ a(x: "A\u{0}B") }"#, true)]
#[case(r#"{ a(x: "A\u{0000000}B") }"#, true)]
#[case(r#"{ a(x: "A\\u0000B") }"#, false)]
#[case(r#"{ a(x: "A\u0041B") }"#, false)]
#[case(r#"{ a(x: "A\u{41}B") }"#, false)]
#[case(r#"{ a(x: "A\u{}B") }"#, false)]
#[case(r#"{ a(x: "A\nB\"") }"#, false)]
#[case("{ a(x: \"\"\"A\\u0000B\"\"\") }", false)]
#[case("{ a(x: \"\"\"A\\\"\"\"\\u0000B\"\"\") }", false)]
#[case("{ a(x: \"\"\"A\"\"\", y: \"\\u0000\") }", true)]
#[case("{ a(x: \"A\", y: \"\"\"\\u0000\"\"\") }", false)]
#[case("{ a } # \\u0000 \"\n{ b(x: \"\\u0000\") }", true)]
#[case("{ a } # \"\\u0000\"", false)]
#[case("{ a(x: \"unterminated\n\\u0000 }", false)]
#[case("{ a(x: \"\\", false)]
#[case("{ a(x: \"\"\"open", false)]
#[case("{ a(x: [\"\"\"\\u0000\"]) }", true)]
#[case("", false)]
fn a_graphql_string_with_a_nul_escape_is_found(#[case] source: &str, #[case] expected: bool) {
    let found = super::graphql_violations(source);

    assert_eq!(found.len(), usize::from(expected));
    assert!(
        found
            .iter()
            .all(|violation| violation.property_path == "query")
    );
}

/// Each line of the document opens a block string that never closes. A scan that looked for the
/// closing quotes from every line would read the megabyte once per line, which takes minutes.
#[rstest]
#[timeout(Duration::from_secs(10))]
fn a_document_of_open_block_strings_is_read_in_the_time_of_its_length() {
    let source = format!("\"\"\"\n{}", "\\\"\"\"\n".repeat(200_000));

    assert_eq!(super::graphql_violations(&source).len(), 0);
}
