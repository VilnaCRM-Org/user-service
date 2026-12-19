use std::net::{IpAddr, Ipv4Addr};

use axum::extract::FromRequestParts as _;
use axum::http::{HeaderValue, Request, header};

use super::{ClientAddress, ClientDetails};

async fn details(request: Request<()>) -> ClientDetails {
    let (mut parts, ()) = request.into_parts();
    ClientDetails::from_request_parts(&mut parts, &())
        .await
        .unwrap()
}

#[tokio::test]
async fn the_details_are_the_address_the_pipeline_resolved_and_the_user_agent() {
    let mut request = Request::new(());
    request
        .extensions_mut()
        .insert(ClientAddress(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7))));
    request.headers_mut().insert(
        header::USER_AGENT,
        HeaderValue::from_static("TestAgent/1.0"),
    );
    assert_eq!(
        details(request).await,
        ClientDetails {
            ip_address: "203.0.113.7".to_owned(),
            user_agent: "TestAgent/1.0".to_owned(),
        }
    );
}

#[tokio::test]
async fn the_details_are_empty_without_an_address_and_a_user_agent() {
    assert_eq!(details(Request::new(())).await, ClientDetails::default());
}

#[tokio::test]
async fn a_user_agent_that_is_not_text_reads_as_empty() {
    let mut request = Request::new(());
    request.headers_mut().insert(
        header::USER_AGENT,
        HeaderValue::from_bytes(&[0xff, 0xfe]).unwrap(),
    );
    assert_eq!(details(request).await.user_agent, "");
}
