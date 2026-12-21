use axum::Extension;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::from_fn;
use axum::routing::get;
use rstest::rstest;
use shared_domain::Locale;
use tower::ServiceExt as _;

use super::{RequestLocale, negotiate, negotiate_locale};

#[rstest]
#[case::the_example("uk-UA,uk;q=0.9,en;q=0.8", Locale::Uk)]
#[case::quality_wins("en;q=0.5,uk;q=0.9", Locale::Uk)]
#[case::order_breaks_a_tie("uk,en", Locale::Uk)]
#[case::english_first("en,uk", Locale::En)]
#[case::unsupported_falls_back("de,fr;q=0.8", Locale::En)]
#[case::unsupported_then_supported("de,uk;q=0.1", Locale::Uk)]
#[case::wildcard_is_ignored("*", Locale::En)]
#[case::only_zero_quality_is_refused("uk;q=0", Locale::En)]
#[case::zero_quality_is_refused("uk;q=0,en;q=0.1", Locale::En)]
#[case::invalid_quality_is_ignored("uk;q=high,en;q=0.1", Locale::En)]
#[case::quality_above_one_is_ignored("uk;q=1.5,en;q=0.1", Locale::En)]
#[case::other_parameter_is_ignored("uk;level=1", Locale::En)]
#[case::one_with_fraction("uk;q=1.000", Locale::Uk)]
#[case::one_with_nonzero_fraction_is_invalid("uk;q=1.5", Locale::En)]
#[case::short_fraction("en;q=0.5,uk;q=0.6", Locale::Uk)]
#[case::long_fraction("en;q=0.5,uk;q=0.5001", Locale::En)]
#[case::empty("", Locale::En)]
fn negotiates_the_locale(#[case] header: &str, #[case] expected: Locale) {
    assert_eq!(negotiate(Some(header)), expected);
}

#[test]
fn defaults_to_english_without_a_header() {
    assert_eq!(negotiate(None), Locale::En);
}

async fn answer(Extension(locale): Extension<Locale>) -> &'static str {
    locale.code()
}

async fn call(accept_language: Option<&str>) -> (String, String) {
    let router = Router::new()
        .route("/", get(answer))
        .layer(from_fn(negotiate_locale));
    let mut request = Request::builder().uri("/");
    if let Some(value) = accept_language {
        request = request.header("accept-language", value);
    }
    let response = router
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let language = response.headers()["content-language"]
        .to_str()
        .unwrap()
        .to_owned();
    let body = axum::body::to_bytes(response.into_body(), 64)
        .await
        .unwrap();
    (language, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn sets_the_locale_extension_and_content_language() {
    let (language, seen) = call(Some("uk-UA,uk;q=0.9,en;q=0.8")).await;

    assert_eq!((language.as_str(), seen.as_str()), ("uk", "uk"));
}

#[tokio::test]
async fn falls_back_to_english_for_an_unsupported_language_or_no_header() {
    assert_eq!(call(Some("de")).await.0, "en");
    assert_eq!(call(None).await.0, "en");
}

async fn chosen(RequestLocale(locale): RequestLocale) -> &'static str {
    locale.code()
}

#[rstest]
#[case(Some("uk"), "uk")]
#[case(None, "en")]
#[tokio::test]
async fn the_extractor_gives_the_negotiated_locale(
    #[case] header: Option<&str>,
    #[case] code: &str,
) {
    let app = Router::new()
        .route("/", get(chosen))
        .layer(from_fn(negotiate_locale));
    let mut request = Request::get("/");
    if let Some(header) = header {
        request = request.header("accept-language", header);
    }

    let response = app
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();

    let bytes = axum::body::to_bytes(response.into_body(), 16)
        .await
        .unwrap();
    assert_eq!(bytes, code);
}

#[tokio::test]
async fn the_extractor_defaults_to_english_without_the_middleware() {
    let app = Router::new().route("/", get(chosen));

    let response = app
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();

    let bytes = axum::body::to_bytes(response.into_body(), 16)
        .await
        .unwrap();
    assert_eq!(bytes, "en");
}
