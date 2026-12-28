use super::*;
use crate::http::auth::needs_a_token;
use utoipa::openapi::path::{HttpMethod, OperationBuilder, PathItemBuilder};
use utoipa::openapi::request_body::RequestBodyBuilder;
use utoipa::openapi::security::SecurityRequirement;
use utoipa::openapi::{ContentBuilder, OpenApiBuilder, PathsBuilder};

type Operations<'a> = Vec<(&'a str, Vec<(HttpMethod, Operation)>)>;

fn operation(body: Option<&str>, security: Option<Vec<()>>) -> Operation {
    let mut builder = OperationBuilder::new();
    if let Some(content_type) = body {
        builder = builder.request_body(Some(
            RequestBodyBuilder::new()
                .content(content_type, ContentBuilder::new().build())
                .build(),
        ));
    }
    let mut operation = builder.build();
    operation.security = security.map(|list| {
        list.into_iter()
            .map(|()| SecurityRequirement::default())
            .collect()
    });
    operation
}

fn document(items: Operations<'_>) -> OpenApi {
    let mut paths = PathsBuilder::new();
    for (path, operations) in items {
        let mut item = PathItemBuilder::new();
        for (method, operation) in operations {
            item = item.operation(method, operation);
        }
        paths = paths.path(path, item.build());
    }
    OpenApiBuilder::new().paths(paths.build()).build()
}

fn value(document: &OpenApi) -> Value {
    serde_json::from_str(&render(document)).unwrap()
}

fn find<'a>(file: &'a Value, path: &str, method: &str) -> &'a Value {
    file["routes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|route| {
            route["pathPattern"] == path
                && route["methods"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|candidate| candidate == method)
        })
        .unwrap_or_else(|| panic!("no route for {method} {path}"))
}

#[test]
fn every_operation_of_the_document_becomes_a_route_and_unrouted_paths_are_dropped() {
    let json_post = || operation(Some("application/json"), None);
    let file = value(&document(vec![
        ("/metrics", vec![(HttpMethod::Get, operation(None, None))]),
        ("/healthz", vec![(HttpMethod::Get, operation(None, None))]),
        (
            "/api/things/{id}",
            vec![
                (HttpMethod::Get, operation(None, None)),
                (HttpMethod::Put, json_post()),
                (HttpMethod::Patch, json_post()),
                (HttpMethod::Delete, operation(None, None)),
                (HttpMethod::Head, operation(None, None)),
            ],
        ),
    ]));

    let paths: Vec<_> = file["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|route| route["pathPattern"].as_str().unwrap())
        .collect();
    assert!(
        paths
            .iter()
            .all(|path| ["/api/things/{id}", GRAPHQL_PATH].contains(path))
    );
    assert_eq!(
        find(&file, "/api/things/{id}", "GET")["methods"],
        json!(["DELETE", "GET", "HEAD"])
    );
    assert_eq!(
        find(&file, "/api/things/{id}", "PUT")["methods"],
        json!(["PATCH", "PUT"])
    );
}

#[test]
fn a_route_carries_the_fields_the_gateway_expects() {
    let file = value(&document(vec![(
        "/api/things",
        vec![(HttpMethod::Post, operation(Some("application/json"), None))],
    )]));

    assert_eq!(
        find(&file, "/api/things", "POST"),
        &json!({
            "methods": ["POST"],
            "pathPattern": "/api/things",
            "service": "user-service",
            "upstreamId": "UPSTREAM",
            "anonymous": false,
            "enforcement": "enforce",
            "bodyLimitBytes": 65_536,
            "requestTimeoutMs": 30_000,
            "idleTimeoutMs": 60_000,
            "retryPolicy": "none",
            "cors": {
                "origins": ["https://crm.example.test"],
                "methods": ["POST"],
                "headers": ["Accept", "Authorization", "Content-Type", "X-Correlation-Id", "X-Request-Id"],
                "allowCredentials": true,
                "maxAgeSeconds": 3_600,
            },
        })
    );
}

#[test]
fn an_operation_without_a_requirement_of_its_own_is_anonymous_only_when_it_says_so() {
    let file = value(&document(vec![
        (
            "/api/open",
            vec![(HttpMethod::Get, operation(None, Some(vec![])))],
        ),
        (
            "/api/closed",
            vec![(HttpMethod::Get, operation(None, Some(vec![()])))],
        ),
        (
            "/api/inherited",
            vec![(HttpMethod::Get, operation(None, None))],
        ),
        (
            "/api/signin",
            vec![(HttpMethod::Post, operation(Some("application/json"), None))],
        ),
        (
            "/api/users",
            vec![
                (HttpMethod::Get, operation(None, None)),
                (HttpMethod::Post, operation(Some("application/json"), None)),
            ],
        ),
    ]));

    assert_eq!(find(&file, "/api/open", "GET")["anonymous"], true);
    assert_eq!(find(&file, "/api/closed", "GET")["anonymous"], false);
    assert_eq!(find(&file, "/api/inherited", "GET")["anonymous"], false);
    assert_eq!(find(&file, "/api/signin", "POST")["anonymous"], true);
    assert_eq!(find(&file, "/api/users", "GET")["anonymous"], false);
    assert_eq!(find(&file, "/api/users", "POST")["anonymous"], true);
}

#[test]
fn the_body_limit_follows_the_request_body() {
    let file = value(&document(vec![
        ("/api/read", vec![(HttpMethod::Get, operation(None, None))]),
        (
            "/api/json",
            vec![(HttpMethod::Post, operation(Some("application/json"), None))],
        ),
        (
            "/api/upload",
            vec![(
                HttpMethod::Post,
                operation(Some("multipart/form-data"), None),
            )],
        ),
    ]));

    assert_eq!(find(&file, "/api/read", "GET")["bodyLimitBytes"], 1024);
    assert_eq!(find(&file, "/api/json", "POST")["bodyLimitBytes"], 65_536);
    assert_eq!(
        find(&file, "/api/upload", "POST")["bodyLimitBytes"],
        2_162_688
    );
}

#[test]
fn a_referenced_request_body_gets_the_json_limit() {
    let mut referenced = operation(None, None);
    referenced.request_body = Some(RefOr::Ref(utoipa::openapi::Ref::new(
        "#/components/requestBodies/Thing",
    )));

    let file = value(&document(vec![(
        "/api/ref",
        vec![(HttpMethod::Post, referenced)],
    )]));

    assert_eq!(find(&file, "/api/ref", "POST")["bodyLimitBytes"], 65_536);
}

#[test]
fn navigation_routes_have_no_cors_policy() {
    let file = value(&document(vec![
        (
            "/api/auth/social/{provider}",
            vec![(HttpMethod::Get, operation(None, Some(vec![])))],
        ),
        (
            "/api/avatars/{key}",
            vec![(HttpMethod::Get, operation(None, Some(vec![])))],
        ),
        (
            "/api/health",
            vec![(HttpMethod::Get, operation(None, None))],
        ),
        (
            "/api/oauth/authorize",
            vec![(HttpMethod::Get, operation(None, None))],
        ),
        ("/api/users", vec![(HttpMethod::Get, operation(None, None))]),
    ]));

    for path in [
        "/api/auth/social/{provider}",
        "/api/avatars/{key}",
        "/api/health",
        "/api/oauth/authorize",
    ] {
        assert!(find(&file, path, "GET").get("cors").is_none(), "{path}");
    }
    assert!(find(&file, "/api/users", "GET").get("cors").is_some());
}

#[test]
fn the_output_is_pretty_json_that_ends_with_a_newline() {
    let text = render(&document(vec![]));

    assert!(text.starts_with("{\n  \"routes\": [\n    {\n"), "{text}");
    assert!(text.ends_with("    }\n  ]\n}\n"), "{text}");
}

#[test]
fn the_graphql_endpoint_is_routed_for_post_only_and_for_every_client() {
    let file = value(&document(vec![]));

    assert_eq!(
        find(&file, "/api/graphql", "POST"),
        &json!({
            "methods": ["POST"],
            "pathPattern": "/api/graphql",
            "service": "user-service",
            "upstreamId": "UPSTREAM",
            "anonymous": true,
            "enforcement": "enforce",
            "bodyLimitBytes": 65_536,
            "requestTimeoutMs": 30_000,
            "idleTimeoutMs": 60_000,
            "retryPolicy": "none",
            "cors": {
                "origins": ["https://crm.example.test"],
                "methods": ["POST"],
                "headers": ["Accept", "Authorization", "Content-Type", "X-Correlation-Id", "X-Request-Id"],
                "allowCredentials": true,
                "maxAgeSeconds": 3_600,
            },
        })
    );
    assert_eq!(file["routes"].as_array().unwrap().len(), 1);
}

#[test]
fn the_real_router_routes_the_graphql_endpoint() {
    let file: Value = serde_json::from_str(&json()).unwrap();

    assert_eq!(find(&file, "/api/graphql", "POST")["anonymous"], true);
}

#[test]
fn the_real_router_opens_exactly_these_operations_that_need_a_token_at_the_service() {
    let file: Value = serde_json::from_str(&json()).unwrap();
    let closed_at_the_service = |method: &str, path: &str| {
        let method = method.parse().unwrap();
        needs_a_token(&method, path)
    };

    let opened: Vec<_> = file["routes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|route| route["anonymous"] == true)
        .flat_map(|route| {
            let path = route["pathPattern"].as_str().unwrap();
            route["methods"]
                .as_array()
                .unwrap()
                .iter()
                .map(move |method| (method.as_str().unwrap(), path))
        })
        .filter(|(method, path)| closed_at_the_service(method, path))
        .collect();

    assert_eq!(opened, CHECKED_BY_THE_SERVICE);
}

#[test]
fn the_real_router_lists_its_health_probe_and_never_the_unrouted_paths() {
    let file: Value = serde_json::from_str(&json()).unwrap();

    let health = find(&file, "/api/health", "GET");
    assert_eq!(health["anonymous"], true);
    assert!(
        file["routes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|route| !UNROUTED.contains(&route["pathPattern"].as_str().unwrap()))
    );
}

#[test]
fn a_scalar_array_that_is_too_wide_is_written_one_item_per_line_and_an_empty_object_inline() {
    let long = "x".repeat(60);
    let value = json!({ "names": [long, long], "none": {}, "short": [1, true, null] });
    let mut text = String::new();

    let start = Place {
        depth: 0,
        column: 0,
        comma: false,
    };

    write_value(&mut text, &value, start);

    assert_eq!(
        text,
        format!(
            "{{\n  \"names\": [\n    \"{long}\",\n    \"{long}\"\n  ],\n  \"none\": {{}},\n  \"short\": [1, true, null]\n}}"
        )
    );
}

fn written(value: &Value) -> String {
    let mut text = String::new();
    let start = Place {
        depth: 0,
        column: 0,
        comma: false,
    };
    write_value(&mut text, value, start);
    text
}

#[test]
fn an_empty_array_is_written_inline() {
    assert_eq!(written(&json!({ "none": [] })), "{\n  \"none\": []\n}");
    assert_eq!(written(&json!([])), "[]");
}

#[test]
fn a_member_array_may_fill_the_line_up_to_the_print_width_and_the_comma_counts() {
    // `  "k": ` is 7 columns; `["` + 89 characters + `"]` is 93, so 100 without a comma and 101 with one.
    let fits = "x".repeat(89);
    let value = json!({ "k": [&fits], "m": [&fits] });

    assert_eq!(
        written(&value),
        format!("{{\n  \"k\": [\n    \"{fits}\"\n  ],\n  \"m\": [\"{fits}\"]\n}}")
    );
}

#[test]
fn an_array_item_that_is_an_array_counts_its_comma_unless_it_is_the_last() {
    // The items sit at column 2; `["` + 94 characters + `"]` is 98: 100 without a comma, 101 with one.
    let fits = "x".repeat(94);
    let value = json!([[&fits], [&fits]]);

    assert_eq!(
        written(&value),
        format!("[\n  [\n    \"{fits}\"\n  ],\n  [\"{fits}\"]\n]")
    );
}

#[test]
fn an_array_that_holds_an_object_is_never_written_inline() {
    assert_eq!(
        written(&json!({ "list": [{ "a": 1 }] })),
        "{\n  \"list\": [\n    {\n      \"a\": 1\n    }\n  ]\n}"
    );
}

#[test]
fn an_empty_array_is_written_inline_even_past_the_print_width() {
    // `  "` + 96 characters + `": ` is 102 columns, so `[]` ends past the print width.
    let key = "k".repeat(96);
    let value = json!({ key.clone(): [] });

    assert_eq!(written(&value), format!("{{\n  \"{key}\": []\n}}"));
}
