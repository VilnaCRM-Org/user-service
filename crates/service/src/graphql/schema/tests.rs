use async_graphql::Request;

use super::*;

const EXPECTED_SDL: &str = include_str!("expected.sdl");

#[test]
fn the_sdl_is_the_documented_schema() {
    assert_eq!(sdl(), EXPECTED_SDL);
}

#[test]
fn the_sdl_lists_the_root_types_first() {
    let text = sdl();
    let query = text.find("type Query {").expect("the SDL has a Query");
    let mutation = text
        .find("type Mutation {")
        .expect("the SDL has a Mutation");

    assert!(text.starts_with("\"Query root.\"\ntype Query {"));
    assert!(query < mutation);
    assert!(
        mutation
            < text
                .find("type AuthPayload ")
                .expect("the SDL has AuthPayload")
    );
}

#[test]
fn the_sdl_has_the_platform_artefacts_of_the_php_snapshot() {
    let text = sdl();
    let snapshot = include_str!("../../../../../.github/graphql-spec/spec");

    for name in [
        "interface Node",
        "scalar Iterable",
        "type AuthPayload implements Node",
        "type AuthPayloadCursorConnection",
        "type AuthPayloadEdge",
        "type AuthPayloadPageInfo",
        "type EmptyResponse implements Node",
        "type EmptyResponseCursorConnection",
        "type HealthCheck implements Node",
        "type HealthCheckPageInfo",
        "input createEmptyResponseInput",
        "type createEmptyResponsePayload",
        "input updateHealthCheckInput",
        "type deleteHealthCheckPayload",
    ] {
        assert!(snapshot.contains(name), "the PHP snapshot lacks `{name}`");
        assert!(text.contains(name), "the SDL lacks `{name}`");
    }
    for line in [
        "node(",
        "emptyResponse(id: ID!): EmptyResponse",
        "healthCheck(id: ID!): HealthCheck",
        "authPayload(id: ID!): AuthPayload",
        "createEmptyResponse(input: createEmptyResponseInput!): createEmptyResponsePayload",
        "deleteHealthCheck(input: deleteHealthCheckInput!): deleteHealthCheckPayload",
    ] {
        assert!(text.contains(line), "the SDL lacks `{line}`");
        assert!(snapshot.contains(line), "the PHP snapshot lacks `{line}`");
    }
}

#[test]
fn twenty_generations_are_byte_identical() {
    let first = sdl();

    for _ in 0..20 {
        assert_eq!(sdl(), first);
    }
}

#[tokio::test]
async fn the_builder_gives_a_schema_with_the_two_roots() {
    let schema: ApiSchema = builder().finish();

    let response = schema.execute(Request::new("{ query: __typename }")).await;
    let mutation = schema
        .execute(Request::new("mutation { mutation: __typename }"))
        .await;

    assert_eq!(
        response.data.into_json().unwrap(),
        serde_json::json!({ "query": "Query" })
    );
    assert_eq!(
        mutation.data.into_json().unwrap(),
        serde_json::json!({ "mutation": "Mutation" })
    );
}

fn nested(depth: usize) -> String {
    let mut query = String::from("name");
    for _ in 0..depth {
        query = format!("ofType {{ {query} }}");
    }
    format!("{{ __schema {{ types {{ fields {{ type {{ {query} }} }} }} }} }}")
}

async fn first_error(schema: &ApiSchema, query: &str) -> String {
    schema
        .execute(Request::new(query))
        .await
        .errors
        .first()
        .map_or_else(String::new, |error| error.message.clone())
}

#[tokio::test]
async fn a_query_deeper_than_the_limit_is_refused() {
    let schema = builder_for(true).finish();

    let shallow = schema.execute(Request::new(nested(3))).await;
    let deep = first_error(&schema, &nested(18)).await;

    assert!(shallow.errors.is_empty(), "{:?}", shallow.errors);
    assert_eq!(deep, "Max query depth should be 20.");
}

#[tokio::test]
async fn a_query_more_complex_than_the_limit_is_refused() {
    let schema = builder_for(true).finish();
    let fields: Vec<String> = (0..MAX_COMPLEXITY)
        .map(|index| format!("a{index}: emptyResponses {{ totalCount }}"))
        .collect();

    let message = first_error(&schema, &format!("{{ {} }}", fields.join(" "))).await;

    assert_eq!(message, "Max query complexity should be 500.");
}

#[tokio::test]
async fn introspection_is_on_in_dev_and_off_in_prod() {
    let dev = builder_for(true).finish();
    let prod = builder_for(false).finish();
    let query = "{ __schema { queryType { name } } }";

    let on = dev.execute(Request::new(query)).await;
    let off = prod.execute(Request::new(query)).await;

    assert_eq!(on.errors.len(), 0);
    assert_eq!(off.errors.len(), 1);
    assert_eq!(
        off.errors.first().unwrap().message,
        "GraphQL introspection is not enabled."
    );
}

#[tokio::test]
async fn no_message_suggests_a_field() {
    let schema = builder_for(true).finish();

    let message = first_error(&schema, "{ emptyResponsez(id: \"x\") { id } }").await;

    assert!(message.starts_with("Unknown field"), "{message}");
    assert!(!message.contains("Did you mean"), "{message}");
}

/// The names that the SDL declares: a type, an interface, an input, an enum, a scalar or a union
/// as `Name`, and every line of its body (a field, an input field, an argument or an enum value)
/// as `Name.member`.
fn declared(sdl: &str) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    let mut current: Option<&str> = None;
    for line in sdl.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if let [
            "type" | "interface" | "input" | "enum" | "scalar" | "union",
            name,
            ..,
        ] = words[..]
        {
            let name = name.split(['{', '(', '=']).next().unwrap_or(name);
            names.insert(name.to_owned());
            current = line.trim_end().ends_with('{').then_some(name);
        } else if line.starts_with('}') {
            current = None;
        } else if let (Some(owner), true) = (current, line.starts_with("  ")) {
            let member = line.trim_start();
            if !member.starts_with('"') {
                let member = member.split([':', '(', ' ']).next().unwrap_or(member);
                names.insert(format!("{owner}.{member}"));
            }
        }
    }
    names
}

#[test]
fn the_sdl_keeps_every_type_and_member_of_the_php_snapshot() {
    let generated = declared(&sdl());

    for name in include_str!("php_members.txt").lines() {
        assert!(generated.contains(name), "the SDL lacks `{name}`");
    }
}
