use std::future::ready;
use std::sync::Arc;

use async_graphql::{EmptyMutation, EmptySubscription, Error, Object, Schema};
use axum::http::StatusCode;
use rstest::rstest;
use serde_json::{Value, json};
use shared_domain::{Arg, Domain, Locale, Translator};

use super::Finalize;
use crate::graphql::problem_to_error;
use crate::http::{Problem, Violation};

#[derive(Debug)]
struct Echo;

impl Translator for Echo {
    fn translate(
        &self,
        locale: Locale,
        domain: Domain,
        key: &str,
        _args: &[(&str, Arg)],
    ) -> String {
        format!("{}/{domain:?}/{key}", locale.code())
    }
}

struct Query;

#[Object]
impl Query {
    async fn conflict(&self) -> Result<String, Error> {
        ready(Err(problem_to_error(Problem::translated(
            StatusCode::CONFLICT,
            "error.x",
            Vec::new(),
        ))))
        .await
    }

    async fn broken(&self) -> Result<String, Error> {
        ready(Err(problem_to_error(
            Problem::new(StatusCode::INTERNAL_SERVER_ERROR).with_detail("SELECT secret"),
        )))
        .await
    }

    async fn invalid(&self) -> Result<String, Error> {
        let violation = Violation {
            property_path: "email".to_owned(),
            message: "not.blank".to_owned(),
            code: Some("NOT_BLANK".to_owned()),
        };
        let problem = Problem::validation_failed(vec![violation]);
        ready(Err(problem_to_error(problem))).await
    }

    async fn bare(&self) -> Result<String, Error> {
        ready(Err(problem_to_error(Problem::new(StatusCode::BAD_REQUEST)))).await
    }

    async fn plain(&self) -> Result<String, Error> {
        ready(Err(Error::new("plain"))).await
    }
}

fn schema(translator: bool) -> Schema<Query, EmptyMutation, EmptySubscription> {
    let builder = Schema::build(Query, EmptyMutation, EmptySubscription).extension(Finalize);
    if translator {
        let translator: Arc<dyn Translator> = Arc::new(Echo);
        builder.data(translator).finish()
    } else {
        builder.finish()
    }
}

async fn first_error(query: &str, locale: Option<Locale>, translator: bool) -> Value {
    let mut request = async_graphql::Request::new(query);
    if let Some(locale) = locale {
        request = request.data(locale);
    }
    let response = schema(translator).execute(request).await;
    serde_json::to_value(response.errors.first().unwrap()).unwrap()
}

#[rstest]
#[case(Some(Locale::Uk), "uk/Messages/error.x")]
#[case(Some(Locale::En), "en/Messages/error.x")]
#[case(None, "en/Messages/error.x")]
#[tokio::test]
async fn a_problem_message_is_translated_into_the_locale_of_the_request(
    #[case] locale: Option<Locale>,
    #[case] message: &str,
) {
    let error = first_error("{ conflict }", locale, true).await;

    assert_eq!(error["message"], message);
    assert_eq!(error["extensions"]["status"], 409);
    assert_eq!(error["extensions"]["code"], "CONFLICT");
}

#[tokio::test]
async fn a_server_error_message_is_the_translated_internal_error() {
    let error = first_error("{ broken }", Some(Locale::Uk), true).await;

    assert_eq!(error["message"], "uk/Messages/error.internal");
    assert_eq!(error["extensions"]["code"], "INTERNAL_SERVER_ERROR");
}

#[tokio::test]
async fn violation_messages_are_translated_too() {
    let error = first_error("{ invalid }", Some(Locale::Uk), true).await;

    assert_eq!(error["message"], "email: uk/Validators/not.blank");
    assert_eq!(error["extensions"]["code"], "VALIDATION_FAILED");
    assert_eq!(
        error["extensions"]["violations"],
        json!([{
            "path": "email",
            "message": "uk/Validators/not.blank",
            "code": "NOT_BLANK",
        }])
    );
}

#[tokio::test]
async fn an_error_that_is_no_problem_keeps_its_message() {
    let error = first_error("{ plain }", Some(Locale::Uk), true).await;

    assert_eq!(error["message"], "plain");
}

#[tokio::test]
async fn without_a_translator_the_untranslated_message_stays() {
    let error = first_error("{ conflict }", Some(Locale::Uk), false).await;

    assert_eq!(error["message"], "error.x");
}

#[tokio::test]
async fn a_suggestion_is_cut_from_every_message() {
    let error = first_error("{ confict }", None, true).await;
    let message = error["message"].as_str().unwrap();

    assert!(message.contains("Unknown field"), "{message}");
    assert!(!message.contains("Did you mean"), "{message}");
    assert_eq!(message, message.trim_end());
}

#[tokio::test]
async fn a_client_error_without_a_detail_keeps_the_message_it_has() {
    let error = first_error("{ bare }", Some(Locale::Uk), true).await;

    assert_eq!(error["extensions"]["status"], 400);
    assert!(error["message"].is_string());
}

async fn refusal_of(query: &str, depth: usize, complexity: usize) -> async_graphql::Response {
    let schema = Schema::build(Query, EmptyMutation, EmptySubscription)
        .extension(Finalize)
        .limit_depth(depth)
        .limit_complexity(complexity)
        .finish();
    schema.execute(async_graphql::Request::new(query)).await
}

#[tokio::test]
async fn a_query_nested_too_deep_is_refused_with_the_limit_named() {
    let response = refusal_of("{ __schema { types { name } } }", 1, 1_000).await;

    assert_eq!(response.errors.len(), 1);
    assert_eq!(response.errors[0].message, "Max query depth should be 20.");
}

#[tokio::test]
async fn a_query_too_complex_is_refused_with_the_limit_named() {
    let response = refusal_of("{ plain conflict }", 20, 1).await;

    assert_eq!(response.errors.len(), 1);
    assert_eq!(
        response.errors[0].message,
        "Max query complexity should be 500."
    );
}
