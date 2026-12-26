use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Extension};
use axum::http::{HeaderName, Request};
use axum::middleware::from_fn_with_state;
use axum::routing::get;
use http_body_util::BodyExt as _;
use rstest::rstest;
use shared_domain::{Counter, Label, Metrics};
use std::sync::atomic::{AtomicU32, Ordering};
use tower::ServiceExt as _;

use super::{ClientAddress, ClientAddressPolicy, OwnAddress, contains, resolve_client_address};
use crate::config::read::Cidr;

#[derive(Debug, Default)]
struct Counting(AtomicU32);

impl Metrics for Counting {
    fn increment(&self, counter: Counter, _labels: &[(Label, &str)]) {
        if counter == Counter::ClientAddressFallbacks {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn set(&self, _gauge: shared_domain::Gauge, _value: f64) {}

    fn observe(
        &self,
        _histogram: shared_domain::Histogram,
        _labels: &[(Label, &str)],
        _value: f64,
    ) {
    }
}

fn cidr(address: &str, prefix: u8) -> Cidr {
    Cidr {
        address: address.parse().unwrap(),
        prefix,
    }
}

#[rstest]
#[case("10.1.2.3", "10.0.0.0", 8, true)]
#[case("11.1.2.3", "10.0.0.0", 8, false)]
#[case("10.0.0.1", "10.0.0.1", 32, true)]
#[case("10.0.0.2", "10.0.0.1", 32, false)]
#[case("203.0.113.9", "0.0.0.0", 0, true)]
#[case("fd00::1", "fd00::", 8, true)]
#[case("fe00::1", "fd00::", 8, false)]
#[case("::1", "::", 0, true)]
#[case("::1", "127.0.0.1", 8, false)]
#[case("::ffff:10.0.0.5", "10.0.0.0", 8, true)]
#[case("::ffff:11.0.0.5", "10.0.0.0", 8, false)]
#[case("127.0.0.1", "::1", 128, false)]
fn a_network_contains_its_addresses(
    #[case] address: &str,
    #[case] network: &str,
    #[case] prefix: u8,
    #[case] expected: bool,
) {
    assert_eq!(
        contains(&cidr(network, prefix), address.parse().unwrap()),
        expected
    );
}

fn policy(metrics: Arc<dyn Metrics>) -> ClientAddressPolicy {
    ClientAddressPolicy::new(
        HeaderName::from_static("x-forwarded-for"),
        vec![cidr("10.0.0.0", 8)],
        metrics,
    )
}

async fn address(Extension(address): Extension<ClientAddress>) -> String {
    address.0.to_string()
}

async fn resolved(peer: Option<&str>, forwarded: Option<&str>) -> (String, u32) {
    let lines: Vec<&[u8]> = forwarded.map(str::as_bytes).into_iter().collect();
    resolved_lines(peer, &lines).await
}

async fn resolved_lines(peer: Option<&str>, forwarded: &[&[u8]]) -> (String, u32) {
    let counting = Arc::new(Counting::default());
    let counted = Arc::clone(&counting);
    let metrics: Arc<dyn Metrics> = counted;
    let state = Arc::new(policy(metrics));
    let mut request = Request::get("/").body(Body::empty()).unwrap();
    for line in forwarded {
        request.headers_mut().append(
            "x-forwarded-for",
            axum::http::HeaderValue::from_bytes(line).unwrap(),
        );
    }
    if let Some(peer) = peer {
        let peer: IpAddr = peer.parse().unwrap();
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer, 4000)));
    }
    let response = Router::new()
        .route("/", get(address))
        .layer(from_fn_with_state(state, resolve_client_address))
        .oneshot(request)
        .await
        .unwrap();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let count = counting.0.load(Ordering::SeqCst);
    (String::from_utf8_lossy(&bytes).into_owned(), count)
}

#[tokio::test]
async fn a_trusted_gateway_names_the_client() {
    assert_eq!(
        resolved(Some("10.0.0.5"), Some("203.0.113.7, 10.0.0.5")).await,
        ("203.0.113.7".to_owned(), 0)
    );
}

#[tokio::test]
async fn the_rightmost_untrusted_address_of_the_header_is_the_client() {
    assert_eq!(
        resolved(Some("10.0.0.5"), Some("garbage, 203.0.113.8")).await,
        ("203.0.113.8".to_owned(), 0)
    );
}

#[tokio::test]
async fn an_entry_that_the_client_prepended_is_ignored() {
    assert_eq!(
        resolved(Some("10.0.0.5"), Some("1.2.3.4, 203.0.113.7")).await,
        ("203.0.113.7".to_owned(), 0)
    );
}

#[tokio::test]
async fn a_chain_of_trusted_proxies_is_skipped() {
    assert_eq!(
        resolved(
            Some("10.0.0.5"),
            Some("1.2.3.4, 203.0.113.7, 10.0.0.9, 10.0.0.8")
        )
        .await,
        ("203.0.113.7".to_owned(), 0)
    );
}

#[tokio::test]
async fn when_every_entry_is_trusted_the_leftmost_is_the_client() {
    assert_eq!(
        resolved(Some("10.0.0.5"), Some("10.0.0.1, 10.0.0.2")).await,
        ("10.0.0.1".to_owned(), 0)
    );
}

#[tokio::test]
async fn an_unparsable_entry_stops_the_walk_and_leaves_the_peer() {
    assert_eq!(
        resolved(Some("10.0.0.5"), Some("203.0.113.7, garbage, 10.0.0.9")).await,
        ("10.0.0.5".to_owned(), 1)
    );
}

#[tokio::test]
async fn a_trusted_gateway_with_an_unusable_header_leaves_the_peer() {
    assert_eq!(
        resolved(Some("10.0.0.5"), Some("garbage")).await,
        ("10.0.0.5".to_owned(), 1)
    );
}

#[tokio::test]
async fn an_untrusted_peer_is_the_client_and_the_forwarded_header_is_counted() {
    assert_eq!(
        resolved(Some("198.51.100.1"), Some("203.0.113.7")).await,
        ("198.51.100.1".to_owned(), 1)
    );
}

#[tokio::test]
async fn without_a_forwarded_header_the_peer_is_the_client_and_nothing_is_counted() {
    assert_eq!(
        resolved(Some("198.51.100.1"), None).await,
        ("198.51.100.1".to_owned(), 0)
    );
}

#[tokio::test]
async fn a_request_without_a_peer_gets_no_address() {
    let (body, count) = resolved(None, Some("203.0.113.7")).await;

    assert_eq!(count, 0);
    assert!(body.contains("Missing request extension"), "{body}");
}

#[tokio::test]
async fn an_ipv4_mapped_peer_is_trusted_by_an_ipv4_network_and_reported_as_ipv4() {
    assert_eq!(
        resolved(Some("::ffff:10.0.0.5"), Some("203.0.113.7")).await,
        ("203.0.113.7".to_owned(), 0)
    );
    assert_eq!(
        resolved(Some("::ffff:10.0.0.5"), Some("10.0.0.9")).await,
        ("10.0.0.9".to_owned(), 0)
    );
    assert_eq!(
        resolved(Some("::ffff:198.51.100.1"), None).await,
        ("198.51.100.1".to_owned(), 0)
    );
    assert_eq!(
        resolved(Some("10.0.0.5"), Some("::ffff:203.0.113.7")).await,
        ("203.0.113.7".to_owned(), 0)
    );
}

#[tokio::test]
async fn a_byte_outside_ascii_only_spoils_the_entries_to_its_left() {
    assert_eq!(
        resolved_lines(Some("10.0.0.5"), &[b"\xff\xfe, 203.0.113.7"]).await,
        ("203.0.113.7".to_owned(), 0)
    );
    assert_eq!(
        resolved_lines(Some("10.0.0.5"), &[b"203.0.113.7, \xff"]).await,
        ("10.0.0.5".to_owned(), 1)
    );
}

#[tokio::test]
async fn every_line_of_the_header_is_read_in_order() {
    assert_eq!(
        resolved_lines(Some("10.0.0.5"), &[b"1.2.3.4", b"203.0.113.7, 10.0.0.9"]).await,
        ("203.0.113.7".to_owned(), 0)
    );
    assert_eq!(
        resolved_lines(Some("10.0.0.5"), &[b"203.0.113.7", b"10.0.0.9"]).await,
        ("203.0.113.7".to_owned(), 0)
    );
}

#[rstest]
#[case("203.0.113.7:5678", "203.0.113.7")]
#[case("[2001:db8::1]:443", "2001:db8::1")]
#[case("[2001:db8::1]", "2001:db8::1")]
#[case("2001:db8::1", "2001:db8::1")]
#[case("fe80::1%eth0", "fe80::1")]
#[case("[fe80::1%eth0]:80", "fe80::1")]
#[case("203.0.113.7:", "")]
#[case("203.0.113.7:ab", "")]
#[case("[2001:db8::1", "")]
#[case("[2001:db8::1]x", "")]
#[case("[2001:db8::1]:", "")]
fn an_entry_loses_its_port_brackets_and_zone(#[case] entry: &str, #[case] expected: &str) {
    let found = super::entry_address(entry.as_bytes()).map(|address| address.to_string());

    assert_eq!(found.unwrap_or_default(), expected);
}

/// Whether the request gets an address of its own, behind the trusted network `10.0.0.0/8`.
async fn own_address(peer: &str, forwarded: Option<&str>) -> Option<IpAddr> {
    let state = Arc::new(policy(Arc::new(Counting::default())));
    let router = Router::new()
        .route(
            "/",
            get(async |own: Option<Extension<OwnAddress>>| {
                own.map_or_else(String::new, |own| own.0.0.to_string())
            }),
        )
        .layer(from_fn_with_state(state, resolve_client_address));
    let mut request =
        Request::get("/").extension(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 4000)));
    if let Some(forwarded) = forwarded {
        request = request.header("x-forwarded-for", forwarded);
    }
    let response = router
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    std::str::from_utf8(&body).unwrap().parse().ok()
}

/// A peer, what its forwarded header says, and the own address of the request.
type Sent = (&'static str, Option<&'static str>, Option<&'static str>);

#[rstest]
#[case::named_by_the_gateway(("10.0.0.1", Some("203.0.113.7"), Some("203.0.113.7")))]
#[case::direct(("203.0.113.7", None, Some("203.0.113.7")))]
#[case::direct_with_a_header(("192.0.2.1", Some("203.0.113.7"), Some("192.0.2.1")))]
#[case::the_gateway_itself(("10.0.0.1", None, None))]
#[case::every_entry_trusted(("10.0.0.1", Some("10.0.0.2"), None))]
#[case::unusable_header(("10.0.0.1", Some("nonsense"), None))]
#[tokio::test]
async fn only_an_address_of_one_client_is_its_own(#[case] sent: Sent) {
    let (peer, forwarded, own) = sent;

    assert_eq!(
        own_address(peer, forwarded).await,
        own.map(|address| address.parse().unwrap())
    );
}
