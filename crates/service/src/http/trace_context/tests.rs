use axum::Router;
use axum::body::Body;
use axum::http::HeaderValue;
use axum::middleware::from_fn;
use axum::routing::get;
use http_body_util::BodyExt as _;
use rstest::rstest;
use shared_domain::port::messaging::TraceContext as _;
use tower::ServiceExt as _;

use super::*;

const TRACE_ID: &str = "0af7651916cd43dd8448eb211c80319c";

fn headers(traceparent: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(TRACEPARENT, HeaderValue::from_str(traceparent).unwrap());
    headers
}

#[rstest]
#[case("00")]
#[case("01")]
fn continues_the_trace_of_a_valid_header_with_a_new_span(#[case] version: &str) {
    let header = format!("{version}-{TRACE_ID}-b7ad6b7169203331-01");

    let context = TraceContext::of(&headers(&header));

    assert_eq!(context.trace_id, TRACE_ID);
    assert!(is_hex(&context.span_id, 16), "{context:?}");
    assert_ne!(context.span_id, "b7ad6b7169203331");
}

#[rstest]
#[case::empty("")]
#[case::short_trace("00-0af7-b7ad6b7169203331-01")]
#[case::zero_trace("00-00000000000000000000000000000000-b7ad6b7169203331-01")]
#[case::zero_parent("00-0af7651916cd43dd8448eb211c80319c-0000000000000000-01")]
#[case::upper_case("00-0AF7651916CD43DD8448EB211C80319C-b7ad6b7169203331-01")]
#[case::forbidden_version("ff-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01")]
#[case::bad_version("0-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01")]
#[case::bad_parent("00-0af7651916cd43dd8448eb211c80319c-b7ad-01")]
#[case::bad_flags("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-1")]
#[case::missing_flags("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331")]
#[case::extra_part("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01-x")]
fn starts_a_new_trace_for_an_invalid_header(#[case] header: &str) {
    let context = TraceContext::of(&headers(header));

    assert!(is_hex(&context.trace_id, 32), "{context:?}");
    assert!(!is_zero(&context.trace_id));
    assert_ne!(context.trace_id, TRACE_ID);
    assert!(is_hex(&context.span_id, 16));
}

#[test]
fn every_request_without_a_header_gets_its_own_ids() {
    let first = TraceContext::of(&HeaderMap::new());
    let second = TraceContext::of(&HeaderMap::new());

    assert_ne!(first.trace_id, second.trace_id);
    assert_ne!(first.span_id, second.span_id);
}

#[test]
fn ignores_a_header_that_is_not_text() {
    let mut headers = HeaderMap::new();
    headers.insert(TRACEPARENT, HeaderValue::from_bytes(b"\xff").unwrap());

    assert_eq!(inbound_trace_id(&headers), None);
}

#[test]
fn outside_a_request_there_is_no_trace_to_carry() {
    assert_eq!(RequestTraceContext.trace_parent(), None);
}

#[tokio::test]
async fn a_request_carries_one_context_to_its_span_and_to_its_events() {
    async fn seen(request: Request) -> String {
        let context = request.extensions().get::<TraceContext>().unwrap();
        let parent = RequestTraceContext.trace_parent().unwrap();
        format!("{} {} {parent}", context.trace_id, context.span_id)
    }
    let router = Router::new().route("/", get(seen)).layer(from_fn(carry));
    let request = Request::get("/")
        .header(TRACEPARENT, format!("00-{TRACE_ID}-b7ad6b7169203331-01"))
        .body(Body::empty())
        .unwrap();

    let response = router.oneshot(request).await.unwrap();

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(body.to_vec()).unwrap();
    let mut parts = text.split(' ');
    let (trace_id, span_id) = (parts.next().unwrap(), parts.next().unwrap());
    assert_eq!(trace_id, TRACE_ID);
    assert_eq!(
        parts.next(),
        Some(format!("00-{TRACE_ID}-{span_id}-01").as_str())
    );
}
