//! `POST /api/oauth/token` over the assembled router and a database of its own: the client
//! credentials grant stores its token and the service accepts the token it signed.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use clap::Parser as _;
use health_check_domain::Dependency;
use http_body_util::BodyExt as _;
use oauth_domain::client::{Client, ClientId, RedirectUri};
use oauth_domain::grant::Grant;
use oauth_domain::repository::ClientRepository as _;
use oauth_domain::secret::ClientSecretHasher as _;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use serde_json::{Value, json};
use service::bootstrap::AvatarPorts;
use service::bootstrap::sign_in::SignInPorts;
use service::bootstrap::social::SocialPorts;
use service::bootstrap::two_factor::TwoFactorPorts;
use service::bootstrap::{Adapters, event_bus, router};
use service::cli::{Cli, Command};
use service::config::Config;
use shared_domain::{Clock, NoAudit};
use shared_infrastructure::persistence::{MIGRATOR, connect_lazy};
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;
use test_support::account_removal::FakeAccountRemover;
use test_support::clock::FakeClock;
use test_support::confirmations::InMemoryConfirmations;
use test_support::id::SequenceUuidGenerator;
use test_support::keys::{JWT_PRIVATE_PEM, JWT_PUBLIC_PEM};
use test_support::kv::FakeKeyValueStore;
use test_support::object_store::FakeObjectStore;
use test_support::probe::StubProbe;
use test_support::registrations::InMemoryRegistrations;
use test_support::users::InMemoryUsers;
use tower::ServiceExt as _;
use user_domain::access_token::{AccessTokenVerifier as _, ROLE_SERVICE};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::crypto::Argon2PasswordHasher;
use user_infrastructure::jwt::{JwtIssuer, JwtSettings, JwtVerifier};

use crate::support::{Scratch, database_url, stderr};

const CLIENT_ID: &str = "ClientCredId";
const CLIENT_SECRET: &str = "ClientCredSecret";
/// `ClientCredId:ClientCredSecret`.
const BASIC: &str = "Basic Q2xpZW50Q3JlZElkOkNsaWVudENyZWRTZWNyZXQ=";
/// `ClientCredId:wrong`.
const BASIC_WRONG: &str = "Basic Q2xpZW50Q3JlZElkOndyb25n";

fn config() -> Config {
    let Command::Serve(mut args) =
        Cli::parse_from(["service", "serve", "--app-env", "dev"]).command
    else {
        panic!("`serve` arguments expected");
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app".to_owned());
    Config::from_args(args).unwrap()
}

fn settings() -> JwtSettings {
    JwtSettings {
        issuer: "vilnacrm-user-service".to_owned(),
        audience: "vilnacrm-api".to_owned(),
        ttl: Duration::from_mins(15),
    }
}

fn social_ports(config: &Config) -> SocialPorts {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    SocialPorts::new(
        connect_lazy(&config.database).unwrap(),
        Arc::new(FakeKeyValueStore::new(clock)),
        config,
    )
    .unwrap()
}

fn two_factor_ports(config: &Config) -> TwoFactorPorts {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    TwoFactorPorts::over_pool(
        connect_lazy(&config.database).unwrap(),
        Arc::new(FakeKeyValueStore::new(clock)),
        config,
    )
    .unwrap()
}

fn sign_in_ports(config: &Config) -> SignInPorts {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    SignInPorts::new(
        connect_lazy(&config.database).unwrap(),
        Arc::new(FakeKeyValueStore::new(clock)),
        config,
    )
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(FakeClock::at(
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_hours(500_000))
            .unwrap(),
    ))
}

fn app(pool: PgPool) -> Router {
    let ids = Arc::new(SequenceUuidGenerator::starting_at(1));
    let adapters = Adapters {
        probes: vec![Arc::new(StubProbe::healthy(Dependency::Database))],
        event_bus: event_bus(),
        clock: clock(),
        uuid_generator: Arc::<SequenceUuidGenerator>::clone(&ids),
        metrics: Arc::new(PrometheusMetrics::new()),
        audit: Arc::new(NoAudit),
        access_tokens: Arc::new(JwtIssuer::new(JWT_PRIVATE_PEM, settings(), clock(), ids).unwrap()),
        verifier: Arc::new(JwtVerifier::new(JWT_PUBLIC_PEM, settings(), clock()).unwrap()),
        rate_limits: None,
        users: Arc::new(InMemoryUsers::new()),
        registrations: Arc::new(InMemoryRegistrations::new()),
        confirmations: Arc::new(InMemoryConfirmations::new()),
        hasher: Arc::new(Argon2PasswordHasher::with_params(8, 1, 1)),
        sign_in: sign_in_ports(&config()),
        two_factor: two_factor_ports(&config()),
        avatars: AvatarPorts::unconnected(&config(), Arc::new(FakeObjectStore::new())),
        social: social_ports(&config()),
        pool,
        account_remover: Arc::new(FakeAccountRemover::new(Arc::new(InMemoryUsers::new()))),
        user_cache: CachedUserRepository::new(
            Arc::new(InMemoryUsers::new()),
            Arc::new(FakeKeyValueStore::new(Arc::new(FakeClock::at(
                SystemTime::UNIX_EPOCH,
            )))),
        ),
    };
    router(adapters, &config()).unwrap()
}

async fn seed(pool: &PgPool) {
    let hash = Sha256ClientSecrets::new().hash(CLIENT_SECRET);
    let client = Client::new(
        ClientId::parse(CLIENT_ID).unwrap(),
        "Service".to_owned(),
        Some(hash),
    )
    .with_redirect_uris(vec![RedirectUri::parse("https://example.com").unwrap()])
    .with_grants(Grant::ALL.to_vec());
    PgClientRepository::new(pool.clone())
        .save(&client)
        .await
        .unwrap();
}

async fn post(
    app: Router,
    content_type: &str,
    authorization: Option<&str>,
    body: &str,
) -> (StatusCode, Value) {
    let mut request = Request::post("/api/oauth/token").header(header::CONTENT_TYPE, content_type);
    if let Some(authorization) = authorization {
        request = request.header(header::AUTHORIZATION, authorization);
    }
    let response = app
        .oneshot(request.body(Body::from(body.to_owned())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_client_gets_a_service_token_that_the_service_verifies_and_that_is_stored(pool: PgPool) {
    seed(&pool).await;

    let (status, body) = post(
        app(pool.clone()),
        "application/json",
        Some(BASIC),
        r#"{"grant_type":"client_credentials","scope":"email profile"}"#,
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["token_type"], "Bearer");
    assert_eq!(body["expires_in"], 3600);
    let token = body["access_token"].as_str().unwrap();
    let verifier = JwtVerifier::new(JWT_PUBLIC_PEM, settings(), clock()).unwrap();
    let principal = verifier.verify(token).unwrap();
    assert_eq!(principal.subject(), CLIENT_ID);
    assert!(principal.has_role(ROLE_SERVICE));
    let (client, scopes): (String, String) =
        sqlx::query_as("SELECT client, scopes::text FROM oauth2_access_tokens")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(client, CLIENT_ID);
    assert!(scopes.contains("email") && scopes.contains("profile"));
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_form_with_body_credentials_gets_a_token(pool: PgPool) {
    seed(&pool).await;

    let (status, body) = post(
        app(pool),
        "application/x-www-form-urlencoded",
        None,
        "grant_type=client_credentials&client_id=ClientCredId&client_secret=ClientCredSecret",
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body["access_token"].is_string());
}

/// What the post-deploy gate does: the Job registers the client, then k6 asks a token for it.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_client_that_the_command_registered_gets_a_token(pool: PgPool) {
    let url = database_url(&pool).await;
    let long_secret = CLIENT_SECRET.repeat(2);
    let registered = Scratch::new().run(
        &["register-oauth-client", "--name", "Post-deploy gate"],
        &[
            ("APP_ENV", "test"),
            ("DATABASE_URL", &url),
            ("REGISTER_CLIENT_ID", CLIENT_ID),
            ("REGISTER_CLIENT_SECRET", &long_secret),
        ],
    );
    assert!(registered.status.success(), "{}", stderr(&registered));

    let (status, body) = post(
        app(pool),
        "application/x-www-form-urlencoded",
        None,
        &format!("grant_type=client_credentials&client_id={CLIENT_ID}&client_secret={long_secret}"),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body["access_token"].is_string());
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn bad_credentials_the_password_grant_and_unknown_grants_are_refused(pool: PgPool) {
    seed(&pool).await;
    let grant = |name: &str| json!({ "grant_type": name }).to_string();

    let wrong = post(
        app(pool.clone()),
        "application/json",
        Some(BASIC_WRONG),
        &grant("client_credentials"),
    )
    .await;
    let unknown = post(
        app(pool.clone()),
        "application/json",
        None,
        r#"{"grant_type":"client_credentials","client_id":"invalidId","client_secret":"invalidSecret"}"#,
    )
    .await;
    let password = post(
        app(pool.clone()),
        "application/json",
        Some(BASIC),
        r#"{"grant_type":"password","username":"a@b.c","password":"pass"}"#,
    )
    .await;
    let invalid = post(
        app(pool.clone()),
        "application/json",
        Some(BASIC),
        &grant("invalidGrant"),
    )
    .await;
    let missing = post(app(pool.clone()), "application/json", Some(BASIC), "{}").await;

    for (status, body) in [&wrong, &unknown] {
        assert_eq!(*status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"], "invalid_client");
        assert_eq!(body["error_description"], "Client authentication failed");
    }
    for (status, body) in [&password, &invalid, &missing] {
        assert_eq!(*status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"], "unsupported_grant_type");
        assert_eq!(
            body["error_description"],
            "The authorization grant type is not supported by the authorization server."
        );
    }
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM oauth2_access_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);
}

/// A service token that the token endpoint issued, and the router that checks it.
async fn issued(pool: &PgPool) -> String {
    issued_for(pool, r#"{"grant_type":"client_credentials"}"#).await
}

/// A service token that the token endpoint issued for `request`.
async fn issued_for(pool: &PgPool, request: &str) -> String {
    seed(pool).await;
    let (_, body) = post(app(pool.clone()), "application/json", Some(BASIC), request).await;
    body["access_token"].as_str().unwrap().to_owned()
}

async fn batch(app: Router, token: &str) -> StatusCode {
    app.oneshot(
        Request::post("/api/users/batch")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{\"users\":[]}"))
            .unwrap(),
    )
    .await
    .unwrap()
    .status()
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_valid_service_token_passes_the_gate_of_the_batch_endpoint(pool: PgPool) {
    let token = issued(&pool).await;

    let status = batch(app(pool), &token).await;

    assert_ne!(status, StatusCode::UNAUTHORIZED);
    assert_ne!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_batch_endpoint_needs_the_users_create_scope_besides_the_role(pool: PgPool) {
    let without = issued(&pool).await;
    let with = issued_for(
        &pool,
        r#"{"grant_type":"client_credentials","scope":"users:create"}"#,
    )
    .await;
    let verifier = JwtVerifier::new(JWT_PUBLIC_PEM, settings(), clock()).unwrap();

    assert!(!verifier.verify(&without).unwrap().has_scope("users:create"));
    assert!(verifier.verify(&with).unwrap().has_scope("users:create"));
    assert_eq!(
        batch(app(pool.clone()), &without).await,
        StatusCode::FORBIDDEN
    );
    let allowed = batch(app(pool), &with).await;
    assert_ne!(allowed, StatusCode::FORBIDDEN);
    assert_ne!(allowed, StatusCode::UNAUTHORIZED);
}

#[test]
fn the_scope_of_the_registry_is_the_scope_the_gate_checks() {
    assert_eq!(
        oauth_domain::scope::Scope::UsersCreate.as_str(),
        user_domain::access_token::SCOPE_USERS_CREATE
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_revoked_service_token_is_refused_with_401(pool: PgPool) {
    let token = issued(&pool).await;
    sqlx::query("UPDATE oauth2_access_tokens SET revoked = TRUE")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(batch(app(pool), &token).await, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_service_token_whose_record_is_gone_is_refused_with_401(pool: PgPool) {
    let token = issued(&pool).await;
    sqlx::query("DELETE FROM oauth2_access_tokens")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(batch(app(pool), &token).await, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_token_of_a_deactivated_or_deleted_client_is_refused_with_401(pool: PgPool) {
    let token = issued(&pool).await;
    sqlx::query("UPDATE oauth2_clients SET active = FALSE")
        .execute(&pool)
        .await
        .unwrap();
    let deactivated = batch(app(pool.clone()), &token).await;
    sqlx::query("DELETE FROM oauth2_clients")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(deactivated, StatusCode::UNAUTHORIZED);
    assert_eq!(batch(app(pool), &token).await, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_store_that_fails_answers_503_to_a_service_token(pool: PgPool) {
    let token = issued(&pool).await;
    let router = app(pool.clone());
    pool.close().await;

    assert_eq!(batch(router, &token).await, StatusCode::SERVICE_UNAVAILABLE);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_request_authenticates_its_client_in_one_way_only(pool: PgPool) {
    seed(&pool).await;
    let both = post(
        app(pool.clone()),
        "application/x-www-form-urlencoded",
        Some(BASIC),
        "grant_type=client_credentials&client_secret=ClientCredSecret",
    )
    .await;
    let other_client = post(
        app(pool.clone()),
        "application/x-www-form-urlencoded",
        Some(BASIC),
        "grant_type=client_credentials&client_id=another",
    )
    .await;
    let same_client = post(
        app(pool.clone()),
        "application/x-www-form-urlencoded",
        Some(BASIC),
        "grant_type=client_credentials&client_id=ClientCredId",
    )
    .await;

    for (status, body) in [&both, &other_client] {
        assert_eq!(*status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"], "invalid_request");
    }
    assert_eq!(same_client.0, StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_confidential_client_without_a_secret_is_an_invalid_request(pool: PgPool) {
    seed(&pool).await;
    let request = format!(r#"{{"grant_type":"client_credentials","client_id":"{CLIENT_ID}"}}"#);

    let (status, body) = post(app(pool), "application/json", None, &request).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "invalid_request");
}
