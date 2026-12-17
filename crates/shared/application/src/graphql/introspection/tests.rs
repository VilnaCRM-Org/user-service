use async_graphql::{EmptyMutation, EmptySubscription, Object, Request, Schema};
use rstest::rstest;

use super::ForbidIntrospection;

struct Query;

#[Object]
impl Query {
    async fn ping(&self) -> &'static str {
        "pong"
    }
}

fn schema() -> Schema<Query, EmptyMutation, EmptySubscription> {
    Schema::build(Query, EmptyMutation, EmptySubscription)
        .extension(ForbidIntrospection)
        .finish()
}

#[rstest]
#[case("{ __schema { queryType { name } } }")]
#[case("{ __type(name: \"Query\") { name } }")]
#[case("{ ping ... on Query { __schema { types { name } } } }")]
#[case("query A { ping } query B { __schema { types { name } } }")]
#[case("{ ...F } fragment F on Query { __type(name: \"Query\") { name } }")]
#[tokio::test]
async fn a_query_that_introspects_is_refused(#[case] query: &str) {
    let response = schema()
        .execute(Request::new(query).operation_name("B"))
        .await;

    assert_eq!(response.errors.len(), 1, "{query}");
    assert_eq!(
        response.errors.first().unwrap().message,
        "GraphQL introspection is not enabled."
    );
}

#[rstest]
#[case("{ ping }")]
#[case("{ ping __typename }")]
#[case("{ ... on Query { ping } }")]
#[case("{ ...F } fragment F on Query { ping }")]
#[tokio::test]
async fn any_other_query_runs(#[case] query: &str) {
    let response = schema().execute(Request::new(query)).await;

    assert!(response.errors.is_empty(), "{:?}", response.errors);
}
