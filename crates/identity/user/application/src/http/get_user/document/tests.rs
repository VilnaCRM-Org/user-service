use axum::http::header::{ACCEPT, CONTENT_TYPE, VARY};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use http_body_util::BodyExt as _;
use rstest::rstest;
use serde_json::{Value, json};

use super::{Format, LdUser, UserOutput};
use crate::query::get_user::UserView;

fn view(two_factor: Option<bool>) -> UserView {
    UserView {
        id: "8be90127-9840-4235-a6da-39b8debfb220".to_owned(),
        email: "a@example.com".to_owned(),
        initials: "AB".to_owned(),
        confirmed: true,
        has_password: true,
        pending_email: None,
        two_factor_enabled: two_factor,
        avatar_url: None,
    }
}

fn accept(value: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_str(value).unwrap());
    headers
}

async fn body_of(response: axum::response::Response) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[rstest]
#[case("application/json", Format::Json)]
#[case("application/ld+json", Format::JsonLd)]
#[case("*/*", Format::Json)]
#[case("application/*", Format::Json)]
#[case("*/json", Format::Json)]
#[case("text/html, application/ld+json", Format::JsonLd)]
#[case("application/ld+json, application/json", Format::JsonLd)]
#[case("application/json;q=0.5, application/ld+json", Format::JsonLd)]
#[case("application/json, application/ld+json;q=0.5", Format::Json)]
#[case("application/ld+json;q=0, application/json", Format::Json)]
#[case("*/*;q=0.1, application/ld+json;q=0.9", Format::JsonLd)]
#[case("APPLICATION/LD+JSON", Format::JsonLd)]
fn the_accept_header_picks_the_format(#[case] header: &str, #[case] expected: Format) {
    assert_eq!(Format::negotiate(&accept(header)).unwrap(), expected);
}

#[rstest]
#[case("")]
#[case("   ")]
fn no_usable_header_means_json(#[case] header: &str) {
    assert_eq!(Format::negotiate(&accept(header)).unwrap(), Format::Json);
    assert_eq!(Format::negotiate(&HeaderMap::new()).unwrap(), Format::Json);
}

#[rstest]
#[case("text/html")]
#[case("application/xml;q=1, text/plain")]
#[case("application/json;q=0")]
#[case("application/json;q=nan")]
#[case(",")]
fn a_header_without_a_known_format_is_406(#[case] header: &str) {
    let problem = Format::negotiate(&accept(header)).unwrap_err();

    assert_eq!(problem.status, StatusCode::NOT_ACCEPTABLE.as_u16());
    assert_eq!(
        problem.detail,
        Some(format!(
            "Requested format \"{header}\" is not supported. Supported MIME types are \"application/json\", \"application/ld+json\"."
        ))
    );
}

#[test]
fn the_formats_name_their_media_types() {
    assert_eq!(Format::Json.media_type(), "application/json");
    assert_eq!(Format::JsonLd.media_type(), "application/ld+json");
}

#[tokio::test]
async fn a_json_item_has_the_output_fields_and_its_type() {
    let response = Format::Json.item(&view(Some(false)));

    assert_eq!(
        response.headers()[CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    assert_eq!(response.headers()[VARY], "Accept");
    assert_eq!(
        body_of(response).await,
        json!({
            "id": "8be90127-9840-4235-a6da-39b8debfb220",
            "email": "a@example.com",
            "initials": "AB",
            "confirmed": true,
            "hasPassword": true,
            "pendingEmail": null,
            "twoFactorEnabled": false,
            "avatarUrl": null
        })
    );
}

#[tokio::test]
async fn the_two_factor_state_is_left_out_when_it_is_not_shown() {
    let body = body_of(Format::Json.item(&view(None))).await;

    assert!(body.get("twoFactorEnabled").is_none());
    assert!(body.get("avatarUrl").is_some());
}

#[tokio::test]
async fn a_json_ld_item_has_its_context_iri_and_type() {
    let response = Format::JsonLd.item(&view(Some(true)));

    assert_eq!(
        response.headers()[CONTENT_TYPE],
        "application/ld+json; charset=utf-8"
    );
    let body = body_of(response).await;
    assert_eq!(body["@context"], "/api/contexts/User");
    assert_eq!(
        body["@id"],
        "/api/users/8be90127-9840-4235-a6da-39b8debfb220"
    );
    assert_eq!(body["@type"], "User");
    assert_eq!(body["twoFactorEnabled"], true);
    assert_eq!(body["email"], "a@example.com");
}

#[test]
fn a_member_has_no_context() {
    let fields = UserOutput::from(&view(None));

    let member = serde_json::to_value(LdUser::member(&fields)).unwrap();

    assert!(member.get("@context").is_none());
    assert_eq!(member["@type"], "User");
}
