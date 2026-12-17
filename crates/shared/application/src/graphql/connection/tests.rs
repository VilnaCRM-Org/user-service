use std::future::ready;

use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema, SimpleObject};
use serde_json::{Value, json};

use super::{CursorConnection, Resource};
use crate::graphql::cursor::{PageArgs, window};

#[derive(Debug, SimpleObject)]
struct Widget {
    id: String,
}

impl Resource for Widget {
    const NAME: &'static str = "Widget";
}

struct Query;

#[Object]
impl Query {
    async fn widgets(
        &self,
        first: Option<i32>,
        after: Option<String>,
    ) -> async_graphql::Result<CursorConnection<Widget>> {
        let args = PageArgs {
            first,
            after,
            ..PageArgs::default()
        };
        let window = window(&args, 5).map_err(crate::graphql::problem_to_error)?;
        let items = (window.start..window.end)
            .map(|index| Widget {
                id: format!("/api/widgets/{index}"),
            })
            .collect();
        ready(Ok(CursorConnection::new(items, window, 5))).await
    }

    async fn nothing(&self) -> CursorConnection<Widget> {
        CursorConnection::empty()
    }
}

async fn run(query: &str) -> Value {
    let schema = Schema::new(Query, EmptyMutation, EmptySubscription);
    let response = schema.execute(query).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    serde_json::to_value(response.data).unwrap()
}

#[test]
fn the_types_are_named_after_the_resource() {
    let sdl = Schema::new(Query, EmptyMutation, EmptySubscription).sdl();

    for name in [
        "type WidgetCursorConnection",
        "type WidgetEdge",
        "type WidgetPageInfo",
    ] {
        assert!(sdl.contains(name), "{name}");
    }
}

#[tokio::test]
async fn a_page_in_the_middle_has_both_neighbours() {
    let data = run(r#"{ widgets(first: 2, after: "MA==") {
        totalCount
        edges { cursor node { id } }
        pageInfo { startCursor endCursor hasNextPage hasPreviousPage }
    } }"#)
    .await;

    assert_eq!(
        data["widgets"],
        json!({
            "totalCount": 5,
            "edges": [
                {"cursor": "MQ==", "node": {"id": "/api/widgets/1"}},
                {"cursor": "Mg==", "node": {"id": "/api/widgets/2"}},
            ],
            "pageInfo": {
                "startCursor": "MQ==",
                "endCursor": "Mg==",
                "hasNextPage": true,
                "hasPreviousPage": true,
            },
        })
    );
}

#[tokio::test]
async fn the_last_page_has_no_next_page() {
    let data = run(
        r#"{ widgets(first: 10, after: "Mg==") { pageInfo { hasNextPage hasPreviousPage } } }"#,
    )
    .await;

    assert_eq!(
        data["widgets"]["pageInfo"],
        json!({"hasNextPage": false, "hasPreviousPage": true})
    );
}

#[tokio::test]
async fn an_empty_connection_has_no_cursor() {
    let data = run("{ nothing { totalCount edges { cursor } pageInfo { startCursor endCursor hasNextPage hasPreviousPage } } }").await;

    assert_eq!(
        data["nothing"],
        json!({
            "totalCount": 0,
            "edges": [],
            "pageInfo": {
                "startCursor": null,
                "endCursor": null,
                "hasNextPage": false,
                "hasPreviousPage": false,
            },
        })
    );
}
