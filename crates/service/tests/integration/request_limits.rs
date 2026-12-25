//! The limits on what one client can ask of a running service: mutations per GraphQL document.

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
