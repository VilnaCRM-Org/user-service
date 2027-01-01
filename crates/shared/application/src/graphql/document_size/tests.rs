use async_graphql::Variables;
use async_graphql::parser::parse_query;
use rstest::rstest;
use serde_json::{Value, json};

use super::is_too_large;

fn too_large(query: &str, variables: Value) -> bool {
    let variables = Variables::from_json(variables);
    is_too_large(
        &parse_query(query).unwrap(),
        variables.iter().map(|(name, value)| (name.as_str(), value)),
    )
}

/// The introspection query of the usual clients.
const INTROSPECTION: &str = "query { __schema { queryType { name } types { ...Full } \
    directives { name args { ...In } } } } \
    fragment Full on __Type { kind name fields(includeDeprecated: true) { name args { ...In } \
    type { ...Ref } } inputFields { ...In } interfaces { ...Ref } possibleTypes { ...Ref } } \
    fragment In on __InputValue { name type { ...Ref } defaultValue } \
    fragment Ref on __Type { kind name ofType { kind name ofType { kind name ofType { kind name \
    ofType { kind name ofType { kind name ofType { kind name } } } } } } }";

#[test]
fn an_introspection_query_is_small() {
    assert!(!too_large(INTROSPECTION, json!({})));
}

#[rstest]
#[case(4_999, false)]
#[case(5_000, true)]
fn the_bound_of_the_parts_counts_the_operation_and_is_inclusive(
    #[case] count: usize,
    #[case] expected: bool,
) {
    assert_eq!(
        too_large(&format!("{{ {} }}", "a ".repeat(count)), json!({})),
        expected
    );
}

/// A document that names the variable `$v` five hundred times in one place of the syntax.
fn repeated(before: &str, place: &str, after: &str) -> String {
    format!("{before}{}{after}", place.repeat(500))
}

#[rstest]
#[case::list(repeated("query($v: In) { a(x: [", "$v ", "]) }"))]
#[case::object(repeated("query($v: In) { a(x: {k: [", "$v ", "]}) }"))]
#[case::fields(repeated("query($v: In) { ", "a(x: $v) ", "}"))]
#[case::field_directives(repeated("query($v: In) { a ", "@skip(if: $v) ", "}"))]
#[case::operation_directives(repeated("query($v: In) ", "@skip(if: $v) ", "{ a }"))]
#[case::inline_fragments(repeated("query($v: In) { ", "... @skip(if: $v) { a } ", "}"))]
#[case::spreads(repeated("query($v: In) { ", "...F @skip(if: $v) ", "} fragment F on Q { a }"))]
#[case::fragment_directives(repeated(
    "query($v: In) { ...F } fragment F on Q ",
    "@skip(if: $v) ",
    "{ a }"
))]
fn a_large_variable_may_not_be_repeated(#[case] query: String) {
    let large = json!({"v": vec![json!({"n": 1}); 250]});

    assert!(too_large(&query, large));
    assert!(!too_large(&query, json!({"v": 1})));
}

#[test]
fn a_large_default_and_a_large_text_count_like_a_large_value() {
    let list = "1 ".repeat(200);
    let default = repeated(&format!("query($v: In = [{list}]) {{ "), "a(x: $v) ", "}");
    let text = repeated("query($v: In) { ", "a(x: $v) ", "}");

    let name = repeated("query($v: In = [A TRUE_VALUE]) { ", "a(x: $v) ", "}");

    assert!(too_large(&default, json!({})));
    assert!(!too_large(&name, json!({})));
    assert!(too_large(&text, json!({"v": "x".repeat(20_000)})));
    assert!(too_large(&text, json!({"v": {"k".repeat(20_000): 1}})));
}

#[test]
fn a_large_variable_may_be_used_once() {
    let users = vec![json!({"email": "a@b.co", "ok": true}); 10_000];

    assert!(!too_large(
        "query($v: In) { a(x: $v) }",
        json!({"v": users})
    ));
}

/// The argument, the list and its items count as one value each.
#[rstest]
#[case(99_998, false)]
#[case(99_999, true)]
fn the_bound_of_the_values_is_inclusive(#[case] items: usize, #[case] expected: bool) {
    assert_eq!(
        too_large("query($v: In) { a(x: $v) }", json!({"v": vec![1; items]})),
        expected
    );
}

#[test]
fn many_operations_may_not_share_a_fragment_with_many_variables() {
    let names = (0..1_000)
        .map(|index| format!("$v{index} "))
        .collect::<Vec<_>>()
        .concat();
    let operations = (0..200)
        .map(|index| format!("query Q{index} {{ ...F }} "))
        .collect::<Vec<_>>()
        .concat();

    assert!(too_large(
        &format!("{operations} fragment F on Q {{ a(x: [{names}]) }}"),
        json!({})
    ));
}

#[rstest]
#[case(8, false)]
#[case(9, true)]
fn the_bound_of_the_arguments_holds_for_fields_and_directives(
    #[case] count: usize,
    #[case] expected: bool,
) {
    let arguments = "b: 1 ".repeat(count);

    assert_eq!(
        too_large(&format!("{{ a({arguments}) }}"), json!({})),
        expected
    );
    assert_eq!(
        too_large(&format!("{{ a @x({arguments}) }}"), json!({})),
        expected
    );
}

#[rstest]
#[case::directives(format!("{{ a {} }}", "@x ".repeat(5_000)))]
#[case::definitions(format!("query({}) {{ a }}", "$v: Int ".repeat(5_000)))]
#[case::arguments(format!("{{ {} }}", "a(b: 1 c: 1 d: 1 e: 1) ".repeat(1_000)))]
#[case::uses(format!("{{ a(b: [{}]) }}", "$v ".repeat(5_000)))]
#[case::operations((0..2_501).map(|index| format!("query Q{index} {{ a }} ")).collect::<Vec<_>>().concat())]
#[case::spread_directives(format!(
    "{{ {} }} fragment F on Q {{ a {} }}",
    "...F ".repeat(100),
    "@x ".repeat(100)
))]
#[case::nested_fragments(nested("query ", 30))]
#[case::nested_in_an_unused_fragment(nested("query { a } fragment F on Q ", 60))]
fn every_part_that_the_validation_visits_counts(#[case] query: String) {
    assert!(too_large(&query, json!({})));
}

/// Five hundred fields within `levels` inline fragments.
fn nested(before: &str, levels: usize) -> String {
    format!(
        "{before} {{ {} {} {} }}",
        "... { ".repeat(levels),
        "a ".repeat(500),
        "} ".repeat(levels)
    )
}
