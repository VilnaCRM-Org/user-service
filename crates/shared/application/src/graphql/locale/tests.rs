use std::future::ready;

use async_graphql::{Context, EmptyMutation, EmptySubscription, Object, Request, Schema};
use rstest::rstest;
use serde_json::json;
use shared_domain::Locale;

use super::request_locale;

struct Query;

#[Object]
impl Query {
    async fn language(&self, ctx: &Context<'_>) -> &'static str {
        ready(request_locale(ctx).code()).await
    }
}

#[rstest]
#[case::ukrainian(Some(Locale::Uk), "uk")]
#[case::english(Some(Locale::En), "en")]
#[case::none(None, "en")]
#[tokio::test]
async fn the_locale_of_the_request_data_is_read_and_english_is_the_fallback(
    #[case] locale: Option<Locale>,
    #[case] expected: &str,
) {
    let mut request = Request::new("{ language }");
    if let Some(locale) = locale {
        request = request.data(locale);
    }

    let response = Schema::new(Query, EmptyMutation, EmptySubscription)
        .execute(request)
        .await;

    assert_eq!(
        response.data.into_json().unwrap(),
        json!({ "language": expected })
    );
}
