use std::collections::BTreeMap;

use async_graphql::Value;
use rstest::rstest;
use serde_json::json;

use super::{Invocation, invocations, is_unreadable, nesting};

fn none() -> BTreeMap<String, Value> {
    BTreeMap::new()
}

fn variables(json: serde_json::Value) -> BTreeMap<String, Value> {
    let serde_json::Value::Object(map) = json else {
        return none();
    };
    map.into_iter()
        .map(|(name, value)| (name, Value::from_json(value).unwrap()))
        .collect()
}

fn fields(found: &[Invocation]) -> Vec<&str> {
    found
        .iter()
        .map(|invocation| invocation.field.as_str())
        .collect()
}

#[test]
fn the_root_fields_of_a_mutation_are_listed_with_their_literal_input() {
    let found = invocations(
        r#"mutation { signInUser(input: {email: "A@b.c", password: "x"}) { id } deleteUser(input: {id: "7"}) { id } }"#,
        None,
        &none(),
    );

    assert_eq!(fields(&found), ["signInUser", "deleteUser"]);
    assert_eq!(found[0].text("email"), Some("A@b.c"));
    assert_eq!(found[1].text("id"), Some("7"));
    assert_eq!(found[1].text("email"), None);
}

#[test]
fn a_variable_is_replaced_by_its_value_and_a_missing_one_is_null() {
    let query = "mutation($i: SignInInput, $e: String) { signInUser(input: $i) { id } \
                 other(input: {email: $e}) { id } }";

    let found = invocations(query, None, &variables(json!({"i": {"email": "v@b.c"}})));

    assert_eq!(found[0].text("email"), Some("v@b.c"));
    assert_eq!(found[1].text("email"), None);
}

#[test]
fn the_default_of_a_variable_applies_when_the_request_leaves_it_out() {
    let query = r#"mutation($i: In = {email: "d@b.c"}) { signInUser(input: $i) { id } }"#;

    let defaulted = invocations(query, None, &none());
    let given = invocations(query, None, &variables(json!({"i": {"email": "g@b.c"}})));
    let nulled = invocations(query, None, &variables(json!({"i": null})));

    assert_eq!(defaulted[0].text("email"), Some("d@b.c"));
    assert_eq!(given[0].text("email"), Some("g@b.c"));
    assert_eq!(nulled[0].text("email"), None);
}

#[test]
fn fragments_and_inline_fragments_are_followed_once_and_a_response_key_counts_once() {
    let query = "mutation { ...A ... on Mutation { b: signOutUser(input: {}) { id } } } \
                 fragment A on Mutation { a: signInUser(input: {email: \"x@y.z\"}) { id } ...A ...B } \
                 fragment B on Mutation { a: deleteUser(input: {id: \"1\"}) { id } c: updateUser(input: {id: \"2\"}) { id } }";

    let found = invocations(query, None, &none());

    assert_eq!(fields(&found), ["signInUser", "updateUser", "signOutUser"]);
}

#[rstest]
#[case("mutation { a: __typename ... on Mutation { a: createUser(input: {}) { id } } }")]
#[case(
    "mutation { a: __typename ...F } fragment F on Mutation { a: createUser(input: {}) { id } }"
)]
fn the_name_of_the_type_never_hides_a_mutation(#[case] query: &str) {
    assert_eq!(fields(&invocations(query, None, &none())), ["createUser"]);
}

#[test]
fn an_unknown_fragment_is_ignored() {
    let found = invocations(
        "mutation { ...Missing signInUser(input: {}) { id } }",
        None,
        &none(),
    );

    assert_eq!(fields(&found), ["signInUser"]);
}

#[rstest]
#[case("mutation A { a(input: {}) { x } } mutation B { b(input: {}) { x } }", Some("B"), vec!["b"])]
#[case("mutation A { a(input: {}) { x } } mutation B { b(input: {}) { x } }", Some("C"), vec![])]
#[case("mutation A { a(input: {}) { x } } mutation B { b(input: {}) { x } }", None, vec![])]
#[case("mutation A { a(input: {}) { x } }", None, vec!["a"])]
#[case("mutation A { a(input: {}) { x } }", Some("A"), vec!["a"])]
#[case("mutation { a(input: {}) { x } }", Some("A"), vec![])]
#[case("query Q { a(input: {}) { x } }", None, vec![])]
#[case("query Q { a(input: {}) { x } } mutation M { b(input: {}) { x } }", Some("M"), vec!["b"])]
#[case("subscription S { a { x } }", None, vec![])]
#[case("{ a(input: {}) { x } }", None, vec![])]
#[case("mutation { broken(", None, vec![])]
#[case("", None, vec![])]
fn the_operation_is_the_named_one_or_the_only_one_and_must_be_a_mutation(
    #[case] query: &str,
    #[case] name: Option<&str>,
    #[case] expected: Vec<&str>,
) {
    assert_eq!(fields(&invocations(query, name, &none())), expected);
}

#[rstest]
#[case("mutation { a { x } }")]
#[case("mutation { a(input: \"text\") { x } }")]
#[case("mutation { a(input: 5) { x } }")]
#[case("mutation { a(other: {email: \"x\"}) { x } }")]
#[case("mutation { a(input: null) { x } }")]
fn an_input_that_is_not_an_object_or_a_list_is_nothing(#[case] query: &str) {
    let found = invocations(query, None, &none());

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].input, Value::Null);
    assert_eq!(found[0].text("email"), None);
}

#[test]
fn a_list_input_has_no_named_members() {
    let found = invocations(
        "mutation { a(input: [{email: \"x\"}]) { x } }",
        None,
        &none(),
    );

    assert_eq!(found[0].text("email"), None);
}

#[test]
fn a_document_nested_deeper_than_the_limit_is_left_alone() {
    let deep = format!("mutation {}a{}", "{ x ".repeat(80), "}".repeat(80));

    assert_eq!(nesting(&deep), 80);
    assert_eq!(invocations(&deep, None, &none()), vec![]);
    assert_eq!(nesting("}}{"), 1);
    assert_eq!(nesting("{}{}{}"), 1);
}

fn nested(levels: usize) -> String {
    format!("mutation {}a{}", "{ a ".repeat(levels), "}".repeat(levels))
}

#[rstest]
#[case(64, vec!["a"])]
#[case(65, vec![])]
#[case(66, vec![])]
fn the_nesting_limit_is_inclusive(#[case] levels: usize, #[case] expected: Vec<&str>) {
    let document = nested(levels);

    assert_eq!(nesting(&document), levels);
    assert_eq!(fields(&invocations(&document, None, &none())), expected);
}

#[test]
fn an_empty_text_input_is_no_text() {
    let found = invocations("mutation { a(input: {email: \"\"}) { x } }", None, &none());

    assert_eq!(found[0].text("email"), None);
}

#[test]
fn braces_in_comments_and_strings_do_not_count_as_nesting() {
    let noise = "{".repeat(100);
    let document = format!(
        "# {noise}\nmutation {{ signInUser(input: {{email: \"{noise}\", note: \"\"\"{noise}\"\"\"}}) {{ x }} }}"
    );

    assert_eq!(nesting(&document), 2);
    let found = invocations(&document, None, &none());
    assert_eq!(fields(&found), vec!["signInUser"]);
    assert_eq!(found[0].text("email"), Some(noise.as_str()));
}

#[rstest]
#[case("\"a\\\"{{{\" {", 1)]
#[case("\"\"\"a\\\"\"\"{{{\"\"\" {", 1)]
#[case("\"open {{ \n {", 1)]
#[case("\"open {{ \r{", 1)]
#[case("\"\"\"open {{ {", 0)]
#[case("[\"\"\"b\"] { {", 2)]
#[case("\"\"\"b\" \"\"\"c\" {", 0)]
#[case("\"\"\"b\" \"\" \"\\\"\"\"c\" {", 1)]
#[case("\"trail\\", 0)]
#[case("\"trail\\\n{", 1)]
#[case("{ # {{\r{ }", 2)]
#[case("\"é{\" {", 1)]
#[case("\"\"\"é\"\"\" {", 1)]
fn comments_and_strings_end_where_graphql_ends_them(#[case] text: &str, #[case] levels: usize) {
    assert_eq!(nesting(text), levels);
}

#[test]
fn a_document_over_the_guard_counts_the_throttled_mutations_it_names() {
    let noise = "{ ".repeat(70);
    let document = format!(
        "mutation {{ a: createUser(input: {noise}x{}) {{ x }} createUser {{ x }} # signOutUser\n \
         b: \"updateUser\" deleteUser {{ x }} unknown {{ x }} }}",
        "} ".repeat(70)
    );

    assert!(nesting(&document) > 64);
    assert_eq!(
        fields(&invocations(&document, None, &none())),
        vec!["createUser", "createUser", "deleteUser"]
    );
}

#[test]
fn a_document_that_the_schema_refuses_for_its_size_is_counted_without_its_inputs() {
    let fields: Vec<String> = (0..200)
        .map(|index| format!("m{index}: createUser(input: $v) {{ x }}"))
        .collect();
    let query = format!("mutation($v: In) {{ {} }}", fields.join(" "));
    let small = variables(json!({"v": {"email": "a@b.co"}}));
    let large = variables(json!({"v": {"email": "a@b.co", "more": vec![1; 1_000]}}));

    let read = invocations(&query, None, &small);
    let counted = invocations(&query, None, &large);

    assert_eq!(read.len(), 200);
    assert_eq!(read[0].text("email"), Some("a@b.co"));
    assert_eq!(counted.len(), 200);
    assert_eq!(counted[0].input, Value::Null);
}

#[rstest]
#[case(128, false)]
#[case(129, true)]
fn a_document_is_unreadable_when_a_name_is_over_the_limit(
    #[case] letters: usize,
    #[case] expected: bool,
) {
    let query = format!("mutation {{ {} }}", "a".repeat(letters));

    assert_eq!(is_unreadable(&query), expected);
}
