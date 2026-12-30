//! The limits on what clients can ask of a running service: mutations per GraphQL document and open
//! connections.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::{Value, json};
use sqlx::PgPool;

use crate::support::{Scratch, Server, database_url, serve, stack_with};

fn mutations(count: usize) -> String {
    let fields: Vec<String> = (0..count)
        .map(|index| format!("m{index}: createHealthCheck(input: {{}}) {{ clientMutationId }}"))
        .collect();
    json!({ "query": format!("mutation {{ {} }}", fields.join(" ")) }).to_string()
}

fn graphql(server: &Server, body: &str) -> Value {
    let headers = [("content-type", "application/json")];
    let answer = server.request("POST", "/api/graphql", &headers, body);
    assert_eq!(answer.status, 200, "{}", answer.body);
    serde_json::from_str(&answer.body).unwrap()
}

async fn server(scratch: &Scratch, pool: &PgPool, extra: &[(&'static str, &str)]) -> Server {
    let owned = stack_with(&database_url(pool).await);
    let mut variables: Vec<(&str, &str)> = owned
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    variables.extend_from_slice(extra);
    serve(scratch, &variables)
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_document_over_the_mutation_limit_runs_nothing(pool: PgPool) {
    let scratch = Scratch::new();
    let server = server(&scratch, &pool, &[]).await;

    let allowed = graphql(&server, &mutations(10));
    let refused = graphql(&server, &mutations(11));

    assert!(allowed["errors"].is_null(), "{allowed}");
    assert!(allowed["data"]["m9"].is_object(), "{allowed}");
    assert!(refused["data"].is_null(), "{refused}");
    assert_eq!(
        refused["errors"][0]["extensions"],
        json!({ "code": "TOO_MANY_MUTATIONS", "status": 400 })
    );
    assert_eq!(
        refused["errors"][0]["message"],
        "A request may hold at most 10 mutations."
    );
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn the_mutation_limit_is_configurable(pool: PgPool) {
    let scratch = Scratch::new();
    let server = server(&scratch, &pool, &[("GRAPHQL_MAX_ROOT_MUTATIONS", "2")]).await;

    let allowed = graphql(&server, &mutations(2));
    let refused = graphql(&server, &mutations(3));

    assert!(allowed["errors"].is_null(), "{allowed}");
    assert_eq!(
        refused["errors"][0]["extensions"]["code"],
        "TOO_MANY_MUTATIONS"
    );
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn the_running_schema_refuses_large_documents_and_repeated_mutations(pool: PgPool) {
    let scratch = Scratch::new();
    let server = server(&scratch, &pool, &[]).await;
    let code = |query: String, variables: Value| {
        let body = json!({ "query": query, "variables": variables }).to_string();
        graphql(&server, &body)["errors"][0]["extensions"]["code"].clone()
    };
    let change = "createHealthCheck(input: {}) { clientMutationId }";
    let copies = format!(
        "query($v: Int) {{ __typename @skip(if: [{}]) }}",
        "$v ".repeat(500)
    );

    assert_eq!(
        code(format!("mutation {{ {change} {change} }}"), json!({})),
        "REPEATED_MUTATION"
    );
    assert_eq!(
        code(format!("{{ {} }}", "a ".repeat(10_001)), json!({})),
        "DOCUMENT_TOO_LARGE"
    );
    assert_eq!(
        code(copies, json!({ "v": vec![0; 1_000] })),
        "DOCUMENT_TOO_LARGE"
    );
    let lists = format!("{{ a(x: {}{}) }}", "[".repeat(20_000), "]".repeat(20_000));
    assert_eq!(code(lists, json!({})), "DOCUMENT_TOO_LARGE");
}

/// Whether the service answered anything on `stream` within `wait`.
fn answered(stream: &mut TcpStream, wait: Duration) -> bool {
    stream.set_read_timeout(Some(wait)).unwrap();
    let mut first = [0_u8; 1];
    matches!(stream.read(&mut first), Ok(1))
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_full_api_listener_accepts_again_when_a_connection_closes(pool: PgPool) {
    let scratch = Scratch::new();
    let server = server(&scratch, &pool, &[("HTTP_MAX_CONNECTIONS", "2")]).await;
    let mut first = server.begin("/ping");
    let _second = server.begin("/ping");
    let mut third = server.begin("/ping");
    write!(third, "\r\n").unwrap();

    let while_full = answered(&mut third, Duration::from_millis(500));
    let alive = server.management_get("/healthz");
    let gauge = server.management_get("/metrics").body;
    write!(first, "\r\n").unwrap();
    let held_one_answers = answered(&mut first, Duration::from_secs(20));
    let after_one_closed = answered(&mut third, Duration::from_secs(20));

    assert!(!while_full);
    assert_eq!((alive.status, alive.body.as_str()), (200, "pong"));
    assert!(
        gauge.contains("\nuser_service_http_open_connections 2\n"),
        "{gauge}"
    );
    assert!(held_one_answers);
    assert!(after_one_closed);
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn an_idle_connection_gives_its_place_back(pool: PgPool) {
    let scratch = Scratch::new();
    let server = server(
        &scratch,
        &pool,
        &[
            ("HTTP_MAX_CONNECTIONS", "1"),
            ("HTTP_HEADER_READ_TIMEOUT", "1s"),
        ],
    )
    .await;
    // A request without `connection: close`: the connection stays open after its answer.
    let mut idle = server.begin_kept_alive("/ping");
    assert!(answered(&mut idle, Duration::from_secs(20)));

    let next = server.get("/ping");

    assert_eq!(next.status, 200);
}
