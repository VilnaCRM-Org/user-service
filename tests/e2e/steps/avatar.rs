//! Steps of `user_avatar.feature`, in the PHP wording of the `AvatarContext`: the uploads, the
//! removals, the reads of the served image and the count of the objects in the store.
#![expect(
    clippy::needless_pass_by_ref_mut,
    reason = "cucumber fixes the step signature: the world arrives by mutable reference"
)]

use std::io::Cursor;

use cucumber::{given, then, when};
use image::{ImageFormat, ImageReader};
use serde_json::{Value, json};
use user_domain::user::normalize_email;

use crate::world::{AppWorld, Outgoing, Principal};

/// The directory of the fixture files (copied from the PHP suite, which story 16.6 deletes).
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/avatar/");

/// The boundary of the multipart bodies that the steps send.
const BOUNDARY: &str = "e2e-avatar-boundary";

/// The password and the initials of a user that a step creates.
const PASSWORD: &str = "Passw0rd1";
const INITIALS: &str = "TU";

/// The path every avatar URL has, and the length of the hexadecimal part of a key.
const AVATAR_PATH: &str = "/api/avatars/";
const KEY_HEX: usize = 32;

/// What the avatar steps remember between the steps of a scenario.
#[derive(Debug, Default)]
pub(crate) struct AvatarScenario {
    stored_before: usize,
    remembered: String,
    avatar_path: String,
    graphql_body: String,
}

/// The number of objects in the store of the scenario.
fn stored(world: &AppWorld) -> usize {
    world
        .fakes()
        .object_store
        .keys()
        .expect("the store works")
        .len()
}

/// The identifier of the user with `email`; the user is registered when nobody has the address.
pub(crate) async fn user_id(world: &mut AppWorld, email: &str) -> String {
    let normalized = normalize_email(email);
    let mut connection = world.connect().await;
    let found: Option<String> =
        sqlx::query_scalar("SELECT id::text FROM users WHERE normalized_email = $1")
            .bind(&normalized)
            .fetch_optional(&mut connection)
            .await
            .expect("the users are readable");
    if let Some(id) = found {
        return id;
    }
    let body = json!({"email": email, "initials": INITIALS, "password": PASSWORD});
    world
        .send(
            "POST",
            "/api/users",
            Some("application/json"),
            &body.to_string(),
        )
        .await;
    assert_eq!(
        world.reply().status,
        201,
        "the user could not be created: {}",
        world.reply().body
    );
    world.reply().json()["id"]
        .as_str()
        .expect("the created user has an id")
        .to_owned()
}

/// The identifier of the signed-in user; the account behind the e-mail address of the scenario
/// user is created on first use, and later requests present its identifier as the subject.
pub(crate) async fn current_user_id(world: &mut AppWorld) -> String {
    let principal = world.principal().cloned().expect("a user is signed in");
    if let Some(id) = principal.id {
        return id;
    }
    let email = principal.email.expect("the signed-in user has an address");
    let id = user_id(world, &email).await;
    world.authenticate(Principal {
        email: Some(email),
        id: Some(id.clone()),
        role: principal.role,
    });
    id
}

/// A multipart body with one file part named `avatar`.
fn upload_body(file_name: &str, contents: &[u8]) -> (String, Vec<u8>) {
    let mut body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"avatar\"; filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(contents);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={BOUNDARY}"), body)
}

async fn upload(world: &mut AppWorld, user: &str, file_name: &str, contents: &[u8]) {
    let (content_type, body) = upload_body(file_name, contents);
    let path = format!("/api/users/{user}/avatar");
    let outgoing = Outgoing::signed_in("POST", &path, body).with_content_type(&content_type);
    world.deliver(outgoing).await;
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIXTURES}{name}")).expect("the fixture file exists")
}

async fn graphql(world: &mut AppWorld, query: &str) {
    let body = json!({ "query": query }).to_string();
    world
        .send("POST", "/api/graphql", Some("application/json"), &body)
        .await;
    world.avatar.graphql_body = world.reply().body.clone();
}

async fn remove_through_graphql(world: &mut AppWorld, id: &str) {
    // The photo limiter counts the changes of the scenario from the first one.
    world.rate_limit_buckets();
    graphql(
        world,
        &format!(
            r#"mutation {{ removeAvatarUser(input: {{id: "/api/users/{id}"}}) {{ user {{ id avatarUrl }} }} }}"#
        ),
    )
    .await;
}

#[given("I note the number of stored avatars")]
fn note_the_number_of_stored_avatars(world: &mut AppWorld) {
    world.avatar.stored_before = stored(world);
}

#[given(expr = "I remember the avatar object of user {string}")]
async fn remember_the_avatar_object_of_user(world: &mut AppWorld, email: String) {
    let mut connection = world.connect().await;
    let key: Option<String> =
        sqlx::query_scalar("SELECT avatar_key FROM users WHERE normalized_email = $1")
            .bind(normalize_email(&email))
            .fetch_one(&mut connection)
            .await
            .expect("the user is readable");
    world.avatar.remembered = key.unwrap_or_default();
}

#[when(expr = "I upload the avatar fixture {string} for the current user")]
#[given(expr = "I upload the avatar fixture {string} for the current user")]
async fn upload_a_fixture_for_the_current_user(world: &mut AppWorld, name: String) {
    let id = current_user_id(world).await;
    upload(world, &id, &name, &fixture(&name)).await;
}

#[when(expr = "I upload the avatar fixture {string} for user {string}")]
async fn upload_a_fixture_for_a_user(world: &mut AppWorld, name: String, email: String) {
    let id = user_id(world, &email).await;
    upload(world, &id, &name, &fixture(&name)).await;
}

#[when(expr = "I upload an avatar file of {int} bytes for the current user")]
async fn upload_a_file_of_bytes(world: &mut AppWorld, bytes: usize) {
    let id = current_user_id(world).await;
    upload(world, &id, "big.png", &vec![b'A'; bytes]).await;
}

#[when("I send an avatar upload without a file part for the current user")]
async fn upload_without_a_file_part(world: &mut AppWorld) {
    let id = current_user_id(world).await;
    let path = format!("/api/users/{id}/avatar");
    let outgoing =
        Outgoing::signed_in("POST", &path, Vec::new()).with_content_type("multipart/form-data");
    world.deliver(outgoing).await;
}

#[when("I remove the avatar of the current user")]
async fn remove_the_avatar_of_the_current_user(world: &mut AppWorld) {
    // The photo limiter counts the changes of the scenario from the first one.
    world.rate_limit_buckets();
    let id = current_user_id(world).await;
    let path = format!("/api/users/{id}/avatar");
    world
        .deliver(Outgoing::signed_in("DELETE", &path, Vec::new()))
        .await;
}

#[when(expr = "I remove the avatar of user {string}")]
async fn remove_the_avatar_of_a_user(world: &mut AppWorld, email: String) {
    let id = user_id(world, &email).await;
    let path = format!("/api/users/{id}/avatar");
    world
        .deliver(Outgoing::signed_in("DELETE", &path, Vec::new()))
        .await;
}

#[when("I delete the current user")]
async fn delete_the_current_user(world: &mut AppWorld) {
    let id = current_user_id(world).await;
    let path = format!("/api/users/{id}");
    world
        .deliver(Outgoing::signed_in("DELETE", &path, Vec::new()))
        .await;
}

#[when(expr = "I request the avatar path {string}")]
async fn request_the_avatar_path(world: &mut AppWorld, path: String) {
    world.deliver(Outgoing::anonymous("GET", &path)).await;
}

#[when("I request the avatar URL from the last response")]
async fn request_the_avatar_url_from_the_last_response(world: &mut AppWorld) {
    let path = world.avatar.avatar_path.clone();
    world.deliver(Outgoing::anonymous("GET", &path)).await;
}

#[when(regex = "^GET request is sen[dt] to the current user endpoint$")]
async fn get_the_current_user(world: &mut AppWorld) {
    let id = current_user_id(world).await;
    let path = format!("/api/users/{id}");
    let outgoing =
        Outgoing::signed_in("GET", &path, Vec::new()).with_content_type("application/json");
    world.deliver(outgoing).await;
}

#[when("I query the avatarUrl of the current user via GraphQL")]
async fn query_the_avatar_url_via_graphql(world: &mut AppWorld) {
    let id = current_user_id(world).await;
    graphql(
        world,
        &format!(r#"{{ user(id: "/api/users/{id}") {{ id avatarUrl }} }}"#),
    )
    .await;
}

#[when("I execute GraphQL mutation removeAvatarUser for the current user")]
async fn remove_through_graphql_for_the_current_user(world: &mut AppWorld) {
    let id = current_user_id(world).await;
    remove_through_graphql(world, &id).await;
}

#[when(expr = "I execute GraphQL mutation removeAvatarUser for user {string}")]
async fn remove_through_graphql_for_a_user(world: &mut AppWorld, email: String) {
    let id = user_id(world, &email).await;
    remove_through_graphql(world, &id).await;
}

/// The path of an avatar URL, which must have the shape `http(s)://host/api/avatars/<key>`.
fn avatar_path(url: &Value) -> String {
    let url = url.as_str().expect("avatarUrl is a string");
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or_else(|| panic!("not an http URL: {url}"));
    let (_, tail) = rest.split_once('/').expect("the URL has a path");
    let path = format!("/{tail}");
    let key = path
        .strip_prefix(AVATAR_PATH)
        .unwrap_or_else(|| panic!("not an avatar path: {path}"));
    let hex = key
        .strip_suffix(".webp")
        .unwrap_or_else(|| panic!("not a webp key: {key}"));
    assert!(
        hex.len() == KEY_HEX
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "not an avatar key: {key}"
    );
    path
}

fn remember_path(world: &mut AppWorld, url: &Value) {
    let path = avatar_path(url);
    world.avatar.remembered = path.rsplit('/').next().unwrap_or_default().to_owned();
    world.avatar.avatar_path = path;
}

/// The user of the last GraphQL answer, which must hold no error.
fn graphql_user(world: &AppWorld) -> Value {
    let body: Value = serde_json::from_str(&world.avatar.graphql_body).expect("the answer is JSON");
    assert!(body.get("errors").is_none(), "{body}");
    let data = &body["data"];
    let user = if data["user"].is_null() {
        &data["removeAvatarUser"]["user"]
    } else {
        &data["user"]
    };
    assert!(user.is_object(), "{body}");
    user.clone()
}

#[then("the avatarUrl in the response should be null")]
fn the_avatar_url_should_be_null(world: &mut AppWorld) {
    let body = world.reply().json();
    assert!(
        body.get("avatarUrl").is_some_and(Value::is_null),
        "avatarUrl must be present and null: {body}"
    );
}

#[then("the avatarUrl in the response should be a webp URL")]
fn the_avatar_url_should_be_a_webp_url(world: &mut AppWorld) {
    let url = world.reply().json()["avatarUrl"].clone();
    remember_path(world, &url);
}

#[then("the GraphQL avatarUrl should be null")]
fn the_graphql_avatar_url_should_be_null(world: &mut AppWorld) {
    assert!(graphql_user(world)["avatarUrl"].is_null());
}

#[then("the GraphQL avatarUrl should be a webp URL")]
fn the_graphql_avatar_url_should_be_a_webp_url(world: &mut AppWorld) {
    let url = graphql_user(world)["avatarUrl"].clone();
    remember_path(world, &url);
}

#[then("the GraphQL response should contain an error")]
fn the_graphql_response_should_contain_an_error(world: &mut AppWorld) {
    let body: Value = serde_json::from_str(&world.avatar.graphql_body).expect("the answer is JSON");
    assert!(
        body["errors"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty()),
        "{body}"
    );
}

#[then(expr = "the served avatar should be a {int} x {int} webp image")]
fn the_served_avatar_should_be_a_webp_image(world: &mut AppWorld, width: u32, height: u32) {
    let reply = world.reply();
    assert_eq!(reply.status, 200, "{}", reply.body);
    assert_eq!(reply.header_values("content-type"), ["image/webp"]);
    let dimensions = ImageReader::with_format(Cursor::new(&reply.bytes), ImageFormat::WebP)
        .into_dimensions()
        .expect("the answer is a WebP image");
    assert_eq!(dimensions, (width, height));
}

#[then("the served avatar should not contain EXIF or GPS metadata")]
fn the_served_avatar_should_not_contain_metadata(world: &mut AppWorld) {
    let bytes = &world.reply().bytes;
    for marker in [&b"EXIF"[..], b"Exif", b"GPS"] {
        assert!(
            !bytes.windows(marker.len()).any(|window| window == marker),
            "the image contains {}",
            String::from_utf8_lossy(marker)
        );
    }
}

#[then("the served avatar should have safe delivery headers")]
fn the_served_avatar_should_have_safe_delivery_headers(world: &mut AppWorld) {
    let reply = world.reply();
    assert_eq!(reply.header_values("x-content-type-options"), ["nosniff"]);
    assert_eq!(reply.header_values("content-type"), ["image/webp"]);
    let cache = reply.header_values("cache-control").join(",");
    assert!(
        cache.contains("immutable") && cache.contains("public"),
        "{cache}"
    );
    let disposition = reply.header_values("content-disposition").join(",");
    assert!(disposition.starts_with("inline"), "{disposition}");
}

#[then("the number of stored avatars should be unchanged")]
fn the_number_of_stored_avatars_should_be_unchanged(world: &mut AppWorld) {
    assert_eq!(stored(world), world.avatar.stored_before);
}

#[then(expr = "the number of stored avatars should have grown by {int}")]
fn the_number_of_stored_avatars_should_have_grown(world: &mut AppWorld, delta: usize) {
    assert_eq!(
        stored(world),
        world.avatar.stored_before.saturating_add(delta)
    );
}

#[then("the remembered avatar object should be gone")]
fn the_remembered_object_should_be_gone(world: &mut AppWorld) {
    assert!(
        !world.avatar.remembered.is_empty(),
        "no avatar was remembered"
    );
    let object = world
        .fakes()
        .object_store
        .get_now(&world.avatar.remembered)
        .expect("the store works");
    assert!(object.is_none(), "the object is still stored");
}

#[then("the remembered avatar object should still exist")]
fn the_remembered_object_should_still_exist(world: &mut AppWorld) {
    assert!(
        !world.avatar.remembered.is_empty(),
        "no avatar was remembered"
    );
    let object = world
        .fakes()
        .object_store
        .get_now(&world.avatar.remembered)
        .expect("the store works");
    assert!(object.is_some(), "the object is gone");
}
