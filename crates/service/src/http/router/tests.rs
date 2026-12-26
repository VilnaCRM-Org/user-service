use std::sync::Arc;
use std::time::Duration;
use std::time::SystemTime;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use health_check_domain::{Dependency, HealthProbe};
use http_body_util::BodyExt as _;
use serde_json::Value;
use shared_domain::{NoAudit, Uuid};
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::PrometheusMetrics;
use test_support::account_removal::FakeAccountRemover;
use test_support::clock::FakeClock;
use test_support::confirmations::InMemoryConfirmations;
use test_support::id::SequenceUuidGenerator;
use test_support::kv::FakeKeyValueStore;
use test_support::object_store::FakeObjectStore;
use test_support::probe::StubProbe;
use test_support::registrations::InMemoryRegistrations;
use test_support::sessions::InMemorySessions;
use test_support::users::{InMemoryUsers, record};
use user_domain::confirmation::ConfirmationToken;
use user_domain::credential::TokenHash as _;
use user_domain::session::{ClientContext, RevocationReason, Session};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::crypto::{Argon2PasswordHasher, Sha256TokenHash};

use crate::bootstrap::AvatarPorts;
use crate::bootstrap::sign_in::SignInPorts;
use crate::bootstrap::social::SocialPorts;
use crate::bootstrap::two_factor::TwoFactorPorts;
use crate::bootstrap::{Adapters, event_bus, router};
use crate::cli::ServeArgs;
use crate::config::Config;
use crate::graphql::handler::EXPLORER_CONTENT_SECURITY_POLICY;
use crate::http::docs::DOCS_CONTENT_SECURITY_POLICY;
use crate::http::headers::DEFAULT_CONTENT_SECURITY_POLICY;
use test_support::keys::{JWT_PRIVATE_PEM, JWT_PUBLIC_PEM};
use tower::ServiceExt as _;
use user_domain::access_token::AccessTokenIssuer as _;
use user_infrastructure::jwt::{JwtIssuer, JwtSettings, JwtVerifier, UnavailableIssuer};

/// Method, path, body, expected status and expected content security policy.
type Route<'a> = (Method, String, Option<&'a str>, StatusCode, &'a str);

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

fn config(app_env: &str) -> Config {
    let mut args = ServeArgs {
        app_env: Some(app_env.to_owned()),
        ..ServeArgs::default()
    };
    args.database.url = Some("postgres://app:unused@127.0.0.1:1/app?sslmode=require".to_owned());
    args.valkey.url = Some("rediss://127.0.0.1:1/0".to_owned());
    args.mail.smtp_encryption = Some("starttls".to_owned());
    args.kafka.security_protocol = Some("ssl".to_owned());
    args.app.secret = Some("a-production-application-secret-of-32-bytes".to_owned());
    args.app.frontend_base_url = Some("https://app.example.com".to_owned());
    args.auth.oauth_encryption_key = Some("a-production-oauth-encryption-key".to_owned());
    args.auth.two_factor_encryption_key =
        Some("MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=".to_owned());
    args.mail.payload_encryption_key = Some("a-production-mail-payload-key-of-32-bytes".to_owned());
    args.avatars.s3_endpoint = Some("https://account.r2.cloudflarestorage.com".to_owned());
    Config::from_args(args).unwrap()
}

/// The clock of the adapters: the epoch, at which the token of [`request`] is valid.
fn clock() -> FakeClock {
    FakeClock::at(SystemTime::UNIX_EPOCH)
}

fn jwt_settings() -> JwtSettings {
    JwtSettings {
        issuer: "vilnacrm-user-service".to_owned(),
        audience: "vilnacrm-api".to_owned(),
        ttl: Duration::from_mins(15),
    }
}

fn sign_in_ports(config: &Config) -> SignInPorts {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    SignInPorts::new(
        connect_lazy(&config.database).unwrap(),
        Arc::new(FakeKeyValueStore::new(clock)),
        config,
    )
    .with_sessions(Arc::new(
        [
            ("user-1", SIGNED_IN),
            (OWNER, OWNER),
            (OTHER, OTHER),
            (GHOST, GHOST),
        ]
        .into_iter()
        .fold(InMemorySessions::default(), |sessions, (subject, owner)| {
            sessions.with(session(&session_id(subject), owner))
        }),
    ))
}

/// The session that the token of `subject` names.
fn session_id(subject: &str) -> String {
    format!("session-{subject}")
}

/// The session `id` of the account `owner`, as the tokens of [`request_as`] name it.
fn session(id: &str, owner: &str) -> Session {
    Session::open(
        id.to_owned(),
        owner.to_owned(),
        ClientContext {
            ip_address: "203.0.113.9".to_owned(),
            user_agent: "agent".to_owned(),
        },
        (
            SystemTime::UNIX_EPOCH,
            SystemTime::UNIX_EPOCH
                .checked_add(Duration::from_hours(1))
                .unwrap(),
        ),
        false,
    )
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

fn social_ports(config: &Config) -> SocialPorts {
    let clock = Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH));
    SocialPorts::new(
        connect_lazy(&config.database).unwrap(),
        Arc::new(FakeKeyValueStore::new(clock)),
        config,
    )
    .unwrap()
}

fn adapters() -> Adapters {
    let probes: Vec<Arc<dyn HealthProbe>> = vec![
        Arc::new(StubProbe::healthy(Dependency::Database)),
        Arc::new(StubProbe::healthy(Dependency::Cache)),
        Arc::new(StubProbe::healthy(Dependency::MessageBroker)),
        Arc::new(StubProbe::healthy(Dependency::KeyMaterial)),
    ];
    Adapters {
        probes,
        event_bus: event_bus(),
        clock: Arc::new(FakeClock::at(SystemTime::UNIX_EPOCH)),
        uuid_generator: Arc::new(SequenceUuidGenerator::starting_at(1)),
        metrics: Arc::new(PrometheusMetrics::new()),
        audit: Arc::new(NoAudit),
        access_tokens: Arc::new(UnavailableIssuer),
        verifier: Arc::new(
            JwtVerifier::new(JWT_PUBLIC_PEM, jwt_settings(), Arc::new(clock())).unwrap(),
        ),
        rate_limits: None,
        users: Arc::new(InMemoryUsers::new().with(record(SIGNED_IN, "user-1"))),
        pool: connect_lazy(&config("test").database).unwrap(),
        registrations: Arc::new(InMemoryRegistrations::new()),
        confirmations: Arc::new(InMemoryConfirmations::new()),
        hasher: Arc::new(Argon2PasswordHasher::with_params(8, 1, 1)),
        sign_in: sign_in_ports(&config("test")),
        avatars: AvatarPorts::unconnected(&config("test"), Arc::new(FakeObjectStore::new())),
        account_remover: Arc::new(FakeAccountRemover::new(Arc::new(InMemoryUsers::new()))),
        two_factor: two_factor_ports(&config("test")),
        user_cache: CachedUserRepository::new(
            Arc::new(InMemoryUsers::new()),
            Arc::new(FakeKeyValueStore::new(Arc::new(FakeClock::at(
                SystemTime::UNIX_EPOCH,
            )))),
        ),
        social: social_ports(&config("test")),
    }
}

async fn send_to(app: &Router, request: Request<Body>) -> Answer {
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

async fn send(app_env: &str, request: Request<Body>) -> Answer {
    let app = router(adapters(), &config(app_env)).unwrap();
    send_to(&app, request).await
}

/// A request of a signed-in user.
fn request(method: Method, path: &str, body: Option<&str>) -> Request<Body> {
    request_as("user-1", method, path, body)
}

/// A request of the user whose identifier is `subject`.
fn request_as(subject: &str, method: Method, path: &str, body: Option<&str>) -> Request<Body> {
    let token = JwtIssuer::new(
        JWT_PRIVATE_PEM,
        jwt_settings(),
        Arc::new(clock()),
        Arc::new(SequenceUuidGenerator::starting_at(1)),
    )
    .unwrap()
    .issue(subject, &session_id(subject))
    .unwrap();
    let builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

fn assert_common_headers(answer: &Answer, policy: &str, route: &str) {
    assert!(answer.headers.contains_key("x-request-id"), "{route}");
    assert_eq!(
        answer.headers["x-content-type-options"], "nosniff",
        "{route}"
    );
    assert_eq!(answer.headers["x-frame-options"], "DENY", "{route}");
    assert_eq!(
        answer.headers["referrer-policy"], "strict-origin-when-cross-origin",
        "{route}"
    );
    assert_eq!(
        answer.headers["strict-transport-security"], "max-age=31536000; includeSubDomains",
        "{route}"
    );
    assert_eq!(answer.headers["cache-control"], "no-store", "{route}");
    assert!(!answer.headers.contains_key("server"), "{route}");
    assert_eq!(answer.headers["content-security-policy"], policy, "{route}");
}

#[tokio::test]
async fn every_route_carries_the_request_id_and_the_security_headers() {
    let graphql = r#"{"query":"{ __typename }"}"#;
    let routes: Vec<Route<'_>> = vec![
        (
            Method::POST,
            "/api/graphql".into(),
            Some(graphql),
            StatusCode::OK,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/api/graphql".into(),
            None,
            StatusCode::OK,
            EXPLORER_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/api/health".into(),
            None,
            StatusCode::NO_CONTENT,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/ping".into(),
            None,
            StatusCode::OK,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/api/docs".into(),
            None,
            StatusCode::OK,
            DOCS_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/api/docs/openapi.json".into(),
            None,
            StatusCode::OK,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/version.json".into(),
            None,
            StatusCode::OK,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/api/docs/swagger-ui.css".into(),
            None,
            StatusCode::OK,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/api/docs/missing.js".into(),
            None,
            StatusCode::NOT_FOUND,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/api/docs/%FF".into(),
            None,
            StatusCode::BAD_REQUEST,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::GET,
            "/api/unknown".into(),
            None,
            StatusCode::NOT_FOUND,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
        (
            Method::DELETE,
            "/api/health".into(),
            None,
            StatusCode::METHOD_NOT_ALLOWED,
            DEFAULT_CONTENT_SECURITY_POLICY,
        ),
    ];
    let app = router(adapters(), &config("dev")).unwrap();
    for (method, path, body, status, policy) in routes {
        let route = format!("{method} {path}");
        let answer = send_to(&app, request(method, &path, body)).await;
        assert_eq!(answer.status, status, "{route}: {}", answer.body);
        assert_common_headers(&answer, policy, &route);
    }
}

#[tokio::test]
async fn an_unknown_route_is_the_404_problem() {
    let answer = send("test", request(Method::GET, "/api/unknown", None)).await;

    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(
        answer.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["status"], 404);
    assert_eq!(body["detail"], "No route matches the request path.");
}

#[tokio::test]
async fn a_wrong_method_is_the_405_problem_with_the_allowed_methods() {
    let answer = send("test", request(Method::DELETE, "/api/health", None)).await;

    assert_eq!(answer.status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        answer.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let mut allowed: Vec<_> = answer.headers[header::ALLOW]
        .to_str()
        .unwrap()
        .split(',')
        .map(str::trim)
        .collect();
    allowed.sort_unstable();
    assert_eq!(allowed, ["GET", "HEAD"]);
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["status"], 405);
}

/// A request that carries no token at all.
fn anonymous(method: Method, path: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())
        .unwrap()
}

/// The paths of the document with every parameter filled in, plus the routes outside it.
fn every_path() -> Vec<String> {
    let (_router, document) = crate::openapi::api_router().split_for_parts();
    let mut paths: Vec<String> = document
        .paths
        .paths
        .keys()
        .map(|path| {
            path.split('/')
                .map(|segment| {
                    if segment.starts_with('{') {
                        "0123456789abcdef0123456789abcdef"
                    } else {
                        segment
                    }
                })
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect();
    paths.extend(
        [
            "/api/graphql",
            "/ping",
            "/healthz",
            "/version.json",
            "/api/docs",
        ]
        .map(str::to_owned),
    );
    paths
}

#[tokio::test]
async fn an_unsupported_method_is_the_405_problem_before_authentication() {
    let app = router(adapters(), &config("test")).unwrap();
    let paths = every_path();
    assert!(paths.len() > 30, "{paths:?}");
    for path in &paths {
        let answer = send_to(&app, anonymous(Method::TRACE, path)).await;

        assert_eq!(answer.status, StatusCode::METHOD_NOT_ALLOWED, "{path}");
        assert!(answer.headers.contains_key(header::ALLOW), "{path}");
        assert_eq!(
            answer.headers[header::CONTENT_TYPE],
            "application/problem+json",
            "{path}"
        );
        let body: Value = serde_json::from_str(&answer.body).unwrap();
        assert_eq!(body["type"], "/errors/405", "{path}");
    }
}

#[tokio::test]
async fn an_unsupported_method_is_the_405_problem_even_with_a_bad_token() {
    let app = router(adapters(), &config("test")).unwrap();
    for path in [
        "/api/avatars/0123456789abcdef0123456789abcdef.webp",
        "/api/oauth/token",
        "/api/users",
    ] {
        let request = Request::builder()
            .method(Method::TRACE)
            .uri(path)
            .header(header::AUTHORIZATION, "Bearer not-a-token")
            .body(Body::empty())
            .unwrap();

        let answer = send_to(&app, request).await;

        assert_eq!(answer.status, StatusCode::METHOD_NOT_ALLOWED, "{path}");
    }
}

#[tokio::test]
async fn a_supported_method_still_needs_authentication() {
    let app = router(adapters(), &config("test")).unwrap();
    for (method, path) in [
        (Method::GET, "/api/users"),
        (
            Method::DELETE,
            "/api/users/0123456789abcdef0123456789abcdef",
        ),
    ] {
        let answer = send_to(&app, anonymous(method, path)).await;

        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn an_unknown_path_without_a_token_keeps_its_authentication_answer() {
    let app = router(adapters(), &config("test")).unwrap();

    let answer = send_to(&app, anonymous(Method::GET, "/api/unknown")).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_page_past_the_largest_integer_is_an_empty_page() {
    for page in ["9223372036854775808", "99999999999999999999999999"] {
        let uri = format!("/api/users?page={page}&itemsPerPage=30");
        let answer = send("test", request(Method::GET, &uri, None)).await;

        assert_eq!(answer.status, StatusCode::OK, "{page}: {}", answer.body);
        assert_eq!(answer.body, "[]", "{page}");
    }
}

#[tokio::test]
async fn a_panicking_probe_is_the_bare_500_problem() {
    let adapters = adapters().with_probe(Arc::new(StubProbe::panicking(Dependency::Database)));
    let app = router(adapters, &config("test")).unwrap();

    let answer = send_to(&app, request(Method::GET, "/api/health", None)).await;

    assert_eq!(answer.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        answer.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );
    assert_eq!(
        answer.body,
        r#"{"type":"/errors/500","title":"An error occurred","status":500,"detail":"Internal Server Error"}"#
    );
    assert_common_headers(&answer, DEFAULT_CONTENT_SECURITY_POLICY, "panic");
}

#[tokio::test]
async fn a_body_over_the_limit_is_the_413_problem() {
    let mut config = config("test");
    config.max_body_bytes = 1024;
    let app = router(adapters(), &config).unwrap();
    let body = format!(
        r#"{{"query":"{{ __typename }}","padding":"{}"}}"#,
        "x".repeat(2048)
    );

    let answer = send_to(&app, request(Method::POST, "/api/graphql", Some(&body))).await;

    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        answer.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );
    assert_common_headers(&answer, DEFAULT_CONTENT_SECURITY_POLICY, "413");
}

#[tokio::test(start_paused = true)]
async fn a_request_over_its_budget_is_the_503_problem() {
    let mut config = config("test");
    config.request_timeout = Duration::from_secs(1);
    config.health_probe_timeout = Duration::from_secs(60);
    let adapters = adapters().with_probe(Arc::new(StubProbe::hanging(Dependency::Database)));
    let app = router(adapters, &config).unwrap();

    let answer = send_to(&app, request(Method::GET, "/api/health", None)).await;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        answer.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["detail"], "The request exceeded its time budget.");
    assert_common_headers(&answer, DEFAULT_CONTENT_SECURITY_POLICY, "503");
}

#[tokio::test]
async fn the_explorer_exists_only_in_dev() {
    let dev = send("dev", request(Method::GET, "/api/graphql", None)).await;
    assert_eq!(dev.status, StatusCode::OK);
    assert!(
        dev.headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert_eq!(
        dev.headers[header::CONTENT_SECURITY_POLICY],
        EXPLORER_CONTENT_SECURITY_POLICY
    );
    for app_env in ["test", "prod"] {
        let answer = send(app_env, request(Method::GET, "/api/graphql", None)).await;
        assert_eq!(answer.status, StatusCode::METHOD_NOT_ALLOWED, "{app_env}");
        assert_eq!(answer.headers[header::ALLOW], "POST", "{app_env}");
        assert_eq!(
            answer.headers[header::CONTENT_TYPE],
            "application/problem+json",
            "{app_env}"
        );
    }
}

#[tokio::test]
async fn the_other_routes_behave_the_same_in_every_mode() {
    let probes = [
        (Method::GET, "/ping", None),
        (Method::GET, "/api/health", None),
        (Method::GET, "/api/unknown", None),
        (
            Method::POST,
            "/api/graphql",
            Some(r#"{"query":"{ __typename }"}"#),
        ),
    ];
    for (method, path, body) in probes {
        let reference = send("dev", request(method.clone(), path, body)).await;
        for app_env in ["test", "prod"] {
            let answer = send(app_env, request(method.clone(), path, body)).await;
            assert_eq!(answer.status, reference.status, "{app_env} {path}");
            assert_eq!(answer.body, reference.body, "{app_env} {path}");
        }
    }
}

#[tokio::test]
async fn a_valid_inbound_request_id_is_kept_and_an_invalid_one_is_replaced() {
    let kept = Request::get("/ping")
        .header("x-request-id", "abc-123")
        .body(Body::empty())
        .unwrap();
    let kept = send("test", kept).await;
    assert_eq!(kept.headers["x-request-id"], "abc-123");

    let invalid = Request::get("/ping")
        .header("x-request-id", "a b")
        .body(Body::empty())
        .unwrap();
    let replaced = send("test", invalid).await;
    assert_ne!(replaced.headers["x-request-id"], "a b");
    assert_eq!(replaced.headers["x-request-id"].len(), 36);
}

#[tokio::test]
async fn no_response_is_compressed_and_no_other_protocol_is_advertised() {
    let app = router(adapters(), &config("test")).unwrap();
    for path in ["/ping", "/api/docs/swagger-ui-bundle.js", "/api/unknown"] {
        let mut bodies = Vec::new();
        for accept_encoding in [None, Some("gzip, deflate, br, zstd")] {
            let mut builder = Request::get(path);
            if let Some(value) = accept_encoding {
                builder = builder.header(header::ACCEPT_ENCODING, value);
            }
            let response = app
                .clone()
                .oneshot(builder.body(Body::empty()).unwrap())
                .await
                .unwrap();
            for name in [header::CONTENT_ENCODING, header::ALT_SVC] {
                assert!(
                    !response.headers().contains_key(&name),
                    "{path} {accept_encoding:?}: {name}"
                );
            }
            bodies.push(response.into_body().collect().await.unwrap().to_bytes());
        }
        assert!(!bodies[0].is_empty(), "{path}");
        assert_eq!(bodies[0], bodies[1], "{path}");
    }
}

/// The types a handler parameter of this crate may have: their rejections are problems.
const ALLOWED_EXTRACTORS: [&str; 9] = [
    // The commit of `/version.json`: a state cannot be refused.
    "State<Arc<str>>",
    "State<ApiSchema>",
    "RequestLocale",
    "ClientDetails",
    "MaybePrincipal",
    "ApiPath<",
    "ApiJson<",
    "ValidatedQuery<",
    "ValidatedJson<",
];

/// The handler sources of the crate: every file under `src/http` and `src/graphql` with a
/// `pub async fn`, except the request id middleware, whose parameters are not extractors.
const HANDLER_SOURCES: [(&str, &str); 4] = [
    ("http/docs.rs", include_str!("../docs.rs")),
    ("http/ping.rs", include_str!("../ping.rs")),
    (
        "graphql/handler.rs",
        include_str!("../../graphql/handler.rs"),
    ),
    ("http/version.rs", include_str!("../version.rs")),
];

/// Returns `name: parameter` for every parameter of a `pub async fn` of `source` whose type is not
/// an allowed extractor.
fn disallowed_parameters(source: &str) -> Vec<String> {
    let mut disallowed = Vec::new();
    for chunk in source.split("pub async fn ").skip(1) {
        let (name, after) = chunk.split_once('(').unwrap();
        let mut depth = 1_usize;
        let mut parameters = vec![String::new()];
        for character in after.chars() {
            match character {
                '(' | '<' => depth = depth.saturating_add(1),
                ')' | '>' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth == 0 {
                break;
            }
            if character == ',' && depth == 1 {
                parameters.push(String::new());
            } else if let Some(current) = parameters.last_mut() {
                current.push(character);
            }
        }
        for parameter in parameters.iter().map(|parameter| parameter.trim()) {
            if parameter.is_empty() {
                continue;
            }
            let kind = parameter
                .split_once(": ")
                .map_or(parameter, |(_, kind)| kind)
                .trim();
            if !ALLOWED_EXTRACTORS
                .iter()
                .any(|allowed| kind.starts_with(allowed))
            {
                disallowed.push(format!("{}: {parameter}", name.trim()));
            }
        }
    }
    disallowed
}

/// The production files under `directory` of `src` that hold a `pub async fn`, as paths relative
/// to `src`.
fn files_with_handlers(directory: &str) -> Vec<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut pending = vec![root.join(directory)];
    let mut found = Vec::new();
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            pending.extend(
                std::fs::read_dir(&path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
        } else if !path.ends_with("tests.rs")
            && std::fs::read_to_string(&path)
                .unwrap()
                .contains("pub async fn ")
        {
            let relative = path.strip_prefix(&root).unwrap();
            found.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    found.sort_unstable();
    found
}

#[test]
fn handlers_use_only_the_problem_aware_extractors() {
    for (file, source) in HANDLER_SOURCES {
        assert_eq!(
            disallowed_parameters(source),
            Vec::<String>::new(),
            "{file}"
        );
    }
    assert!(
        HANDLER_SOURCES[0]
            .1
            .contains("ApiPath(file): ApiPath<String>")
    );
    assert!(HANDLER_SOURCES[2].1.contains("ApiJson(body): ApiJson<"));
    let mut expected: Vec<String> = HANDLER_SOURCES
        .iter()
        .map(|(file, _)| (*file).to_owned())
        .chain(
            [
                "http/auth.rs",
                "http/client_address.rs",
                "http/cors.rs",
                "http/headers.rs",
                "http/passkey_gate.rs",
                "http/rate_limit.rs",
                "http/request_id.rs",
                "http/session_gate.rs",
            ]
            .map(str::to_owned),
        )
        .collect();
    expected.sort_unstable();
    let mut found = files_with_handlers("http");
    found.extend(files_with_handlers("graphql"));
    found.sort_unstable();
    assert_eq!(found, expected);
}

#[rstest::rstest]
#[case::raw_path("pub async fn h(Path(file): Path<String>) -> Response {}")]
#[case::raw_json("pub async fn h(State(s): State<ApiSchema>, Json(b): Json<Value>) -> Response {}")]
#[case::raw_query("pub async fn h(Query(q): Query<Params>) -> Response {}")]
#[case::raw_body("pub async fn h(body: String) -> Response {}")]
fn the_extractor_check_reports_a_planted_violation(#[case] source: &str) {
    assert_eq!(disallowed_parameters(source).len(), 1, "{source}");
}

#[test]
fn the_extractor_check_accepts_the_allowed_extractors() {
    let source = "pub async fn h(State(s): State<ApiSchema>, ApiPath(f): ApiPath<String>, \
        ApiJson(b): ApiJson<Map<String, Value>>, ValidatedQuery(q): ValidatedQuery<Q>, \
        ValidatedJson(j): ValidatedJson<J>) -> Response {}";

    assert_eq!(disallowed_parameters(source), Vec::<String>::new());
}

#[tokio::test]
async fn a_body_above_the_limit_is_the_413_problem_before_the_handler() {
    let too_large = "x".repeat(70_000);
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/graphql")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CONTENT_LENGTH, too_large.len())
        .body(Body::from(too_large))
        .unwrap();

    let answer = send("test", request).await;

    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE);
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["detail"], "Request body too large.");
    assert_eq!(answer.headers["cache-control"], "no-store");
}

#[tokio::test]
async fn another_method_on_a_known_path_is_the_405_problem_with_allow() {
    let answer = send("test", request(Method::DELETE, "/api/health", None)).await;

    assert_eq!(answer.status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(answer.headers.contains_key(header::ALLOW));
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["type"], "/errors/405");
    assert_eq!(body["title"], "Method Not Allowed");
    assert_eq!(
        body["detail"],
        "The requested HTTP method is not allowed on this resource."
    );
}

#[tokio::test]
async fn the_language_of_the_request_is_negotiated_and_announced() {
    let request = Request::builder()
        .uri("/api/unknown")
        .header(header::ACCEPT_LANGUAGE, "uk-UA,uk;q=0.9")
        .body(Body::empty())
        .unwrap();

    let answer = send("test", request).await;

    assert_eq!(answer.headers[header::CONTENT_LANGUAGE], "uk");
}

#[tokio::test]
async fn a_preflight_of_an_unlisted_origin_gets_no_cors_headers() {
    let request = Request::builder()
        .method(Method::OPTIONS)
        .uri("/api/health")
        .header(header::ORIGIN, "https://evil.example.org")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .body(Body::empty())
        .unwrap();

    let answer = send("test", request).await;

    assert!(
        !answer
            .headers
            .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
    );
}

#[tokio::test]
async fn a_graphql_batch_is_the_400_about_blank_problem() {
    let answer = send(
        "test",
        request(
            Method::POST,
            "/api/graphql",
            Some(r#"[{"query":"{ __typename }"}]"#),
        ),
    )
    .await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["type"], "about:blank");
    assert_eq!(body["title"], "Bad Request");
    assert_eq!(
        body["detail"],
        "GraphQL batch requests are not allowed. Use individual requests (OWASP API2:2023)."
    );
}

#[rstest::rstest]
#[case::dev("dev", true)]
#[case::test("test", true)]
#[case::prod("prod", false)]
#[tokio::test]
async fn introspection_is_refused_only_in_prod(#[case] env: &str, #[case] allowed: bool) {
    let body = r#"{"query":"{ __schema { queryType { name } } }"}"#;

    let answer = send(env, request(Method::POST, "/api/graphql", Some(body))).await;

    assert_eq!(answer.status, StatusCode::OK);
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body.get("errors").is_none(), allowed, "{body}");
}

#[tokio::test]
async fn a_graphql_error_carries_status_and_code() {
    let body = r#"{"query":"{ emptyResponses(after: \"!\") { totalCount } }"}"#;
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/graphql")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT_LANGUAGE, "uk")
        .body(Body::from(body))
        .unwrap();

    let answer = send("test", request).await;

    let body: Value = serde_json::from_str(&answer.body).unwrap();
    let error = &body["errors"][0];
    assert_eq!(error["extensions"]["status"], 400);
    assert_eq!(error["extensions"]["code"], "BAD_REQUEST");
    assert_eq!(error["message"], "The cursor is invalid.");
}

#[tokio::test]
async fn a_client_ip_header_that_is_not_a_header_name_falls_back_to_x_forwarded_for() {
    let mut config = config("dev");
    config.gateway.client_ip_header = "not a header".to_owned();
    let app = router(adapters(), &config).unwrap();

    let answer = send_to(&app, request(Method::GET, "/api/ping", None)).await;

    assert!(answer.headers.contains_key("x-request-id"));
}

/// The account of the token that `request` carries: its subject is the address `user-1`.
const SIGNED_IN: &str = "8be90127-9840-4235-a6da-39b8debfb990";
const OWNER: &str = "8be90127-9840-4235-a6da-39b8debfb220";
const OTHER: &str = "8be90127-9840-4235-a6da-39b8debfb221";
const GHOST: &str = "8be90127-9840-4235-a6da-39b8debfb998";

fn with_users() -> Adapters {
    let mut adapters = adapters();
    let users = Arc::new(
        InMemoryUsers::new()
            .with(record(SIGNED_IN, "user-1"))
            .with(record(OWNER, "owner@example.com"))
            .with(record(OTHER, "other@example.com")),
    );
    adapters.account_remover = Arc::new(FakeAccountRemover::new(Arc::clone(&users)));
    adapters.users = users;
    adapters
}

async fn read(subject: &str, path: &str, accept: Option<&str>) -> Answer {
    let app = router(with_users(), &config("test")).unwrap();
    let mut request = request_as(subject, Method::GET, path, None);
    if let Some(accept) = accept {
        request
            .headers_mut()
            .insert(header::ACCEPT, accept.parse().unwrap());
    }
    send_to(&app, request).await
}

async fn graphql(subject: Option<&str>, query: &str) -> Value {
    let app = router(with_users(), &config("test")).unwrap();
    let body = serde_json::json!({ "query": query }).to_string();
    let mut request = match subject {
        Some(subject) => request_as(subject, Method::POST, "/api/graphql", Some(&body)),
        None => Request::builder()
            .method(Method::POST)
            .uri("/api/graphql")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap(),
    };
    request.headers_mut().remove(header::ACCEPT_LANGUAGE);
    serde_json::from_str(&send_to(&app, request).await.body).unwrap()
}

#[tokio::test]
async fn the_owner_reads_the_own_record_and_the_list_holds_it_alone() {
    let item = read(OWNER, &format!("/api/users/{OWNER}"), None).await;
    let list = read(OWNER, "/api/users?page=1&itemsPerPage=10", None).await;

    assert_eq!(item.status, StatusCode::OK);
    let item: Value = serde_json::from_str(&item.body).unwrap();
    assert_eq!(item["id"], OWNER);
    assert_eq!(item["email"], "owner@example.com");
    assert_eq!(item["twoFactorEnabled"], false);
    assert_eq!(item["avatarUrl"], Value::Null);
    let list: Value = serde_json::from_str(&list.body).unwrap();
    assert_eq!(list.as_array().map(Vec::len), Some(1));
    assert_eq!(list[0]["id"], OWNER);
}

#[tokio::test]
async fn the_list_is_a_hydra_collection_for_json_ld() {
    let answer = read(OWNER, "/api/users?page=1", Some("application/ld+json")).await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(
        answer.headers[header::CONTENT_TYPE],
        "application/ld+json; charset=utf-8"
    );
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["@id"], "/api/users");
    assert_eq!(body["totalItems"], 1);
    assert_eq!(body["view"]["@id"], "/api/users?page=1");
}

#[tokio::test]
async fn another_users_record_is_the_403_problem() {
    let answer = read(OWNER, &format!("/api/users/{OTHER}"), None).await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["type"], "/errors/403");
    assert_eq!(body["detail"], "Access Denied.");
    assert!(!answer.body.contains("twoFactorEnabled"));
}

#[rstest::rstest]
#[case::missing("8be90127-9840-4235-a6da-39b8debfb999")]
#[case::too_long("8be90127-9840-4235-a6da-39b8debfb221a")]
#[case::not_a_uuid("aaaaaa")]
#[tokio::test]
async fn a_missing_or_malformed_id_is_the_404_problem(#[case] id: &str) {
    let answer = read(OWNER, &format!("/api/users/{id}"), None).await;

    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["detail"], "Not Found");
}

#[rstest::rstest]
#[case::unknown("/api/users?foo=1", "Invalid query parameter")]
#[case::empty("/api/users?page=1&itemsPerPage=", "Invalid pagination value")]
#[case::negative("/api/users?page=1&itemsPerPage=-100", "Invalid pagination value")]
#[case::above("/api/users?itemsPerPage=101", "Invalid pagination value")]
#[tokio::test]
async fn a_bad_query_of_the_list_is_the_400_problem(#[case] path: &str, #[case] title: &str) {
    let answer = read(OWNER, path, None).await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(body["title"], title);
    assert_eq!(body["type"], "/errors/400");
}

#[tokio::test]
async fn an_anonymous_read_is_the_401_problem() {
    let app = router(with_users(), &config("test")).unwrap();

    for path in ["/api/users", &format!("/api/users/{OWNER}")] {
        let request = Request::get(path).body(Body::empty()).unwrap();

        let answer = send_to(&app, request).await;

        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn graphql_reads_the_own_record_by_iri_and_through_the_connection() {
    let query = format!(
        r#"{{ user(id: "/api/users/{OWNER}") {{ id email twoFactorEnabled hasPassword avatarUrl }}
            users(first: 1) {{ totalCount edges {{ cursor node {{ id }} }} pageInfo {{ hasNextPage }} }}
            meUser {{ id initials confirmed }} }}"#
    );

    let body = graphql(Some(OWNER), &query).await;

    assert!(body.get("errors").is_none(), "{body}");
    let data = &body["data"];
    assert_eq!(data["user"]["id"], format!("/api/users/{OWNER}"));
    assert_eq!(data["user"]["twoFactorEnabled"], false);
    assert_eq!(data["user"]["hasPassword"], true);
    assert_eq!(data["user"]["avatarUrl"], Value::Null);
    assert_eq!(data["users"]["totalCount"], 1);
    assert_eq!(data["users"]["edges"][0]["cursor"], "MA==");
    assert_eq!(data["users"]["pageInfo"]["hasNextPage"], false);
    assert_eq!(data["meUser"]["id"], format!("/api/users/{OWNER}"));
    assert_eq!(data["meUser"]["initials"], "AB");
}

#[rstest::rstest]
#[case::missing("/api/users/8be90127-9840-4235-a6da-39b8debfb999")]
#[case::too_long("/api/users/8be90127-9840-4235-a6da-39b8debfb221a")]
#[case::not_an_iri("aaaaaa")]
#[tokio::test]
async fn graphql_answers_null_for_a_user_that_does_not_exist(#[case] id: &str) {
    let body = graphql(Some(OWNER), &format!(r#"{{ user(id: "{id}") {{ id }} }}"#)).await;

    assert_eq!(body, serde_json::json!({ "data": { "user": null } }));
}

#[tokio::test]
async fn graphql_refuses_the_record_of_another_user() {
    let body = graphql(
        Some(OWNER),
        &format!(r#"{{ user(id: "/api/users/{OTHER}") {{ id twoFactorEnabled }} }}"#),
    )
    .await;

    let error = &body["errors"][0];
    assert_eq!(error["message"], "Access Denied.");
    assert_eq!(error["extensions"]["status"], 403);
    assert_eq!(error["extensions"]["code"], "FORBIDDEN");
    assert_eq!(body["data"]["user"], Value::Null);
}

#[rstest::rstest]
#[case::user(r#"{ user(id: "/api/users/8be90127-9840-4235-a6da-39b8debfb220") { id } }"#)]
#[case::users("{ users { totalCount } }")]
#[case::me("{ meUser { id } }")]
#[tokio::test]
async fn graphql_refuses_an_anonymous_caller(#[case] query: &str) {
    let body = graphql(None, query).await;

    assert_eq!(body["errors"][0]["message"], "Access Denied.");
}

#[tokio::test]
async fn a_token_of_a_deleted_account_is_the_401_problem() {
    let ghost = GHOST;
    let app = router(with_users(), &config("test")).unwrap();
    let body = r#"{"query":"{ meUser { id } }"}"#;

    let answer = send_to(
        &app,
        request_as(ghost, Method::POST, "/api/graphql", Some(body)),
    )
    .await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert!(
        answer.body.contains("Authentication required."),
        "{}",
        answer.body
    );
}

#[tokio::test]
async fn a_token_whose_session_was_revoked_is_the_401_problem_until_it_expires() {
    let mut revoked = session(&session_id(OWNER), OWNER);
    revoked.revoke(SystemTime::UNIX_EPOCH, RevocationReason::Logout);
    let mut adapters = with_users();
    adapters.sign_in = adapters
        .sign_in
        .with_sessions(Arc::new(InMemorySessions::default().with(revoked)));
    let app = router(adapters, &config("test")).unwrap();

    let answer = send_to(&app, request_as(OWNER, Method::GET, "/api/users", None)).await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", answer.body);
    assert_eq!(answer.headers[header::WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test]
async fn a_session_store_that_fails_answers_503_to_an_authenticated_request() {
    let mut adapters = with_users();
    adapters.sign_in = adapters
        .sign_in
        .with_sessions(Arc::new(InMemorySessions::default().failing()));
    let app = router(adapters, &config("test")).unwrap();

    let answer = send_to(&app, request_as(OWNER, Method::GET, "/api/users", None)).await;

    assert_eq!(
        answer.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        answer.body
    );
}

fn registered(registrations: &Arc<InMemoryRegistrations>) -> Adapters {
    let mut adapters = adapters();
    adapters.registrations = Arc::<InMemoryRegistrations>::clone(registrations);
    adapters
}

#[tokio::test]
async fn a_registration_over_rest_answers_201_with_the_user_and_stores_it() {
    let registrations = Arc::new(InMemoryRegistrations::new());
    let app = router(registered(&registrations), &config("test")).unwrap();
    let body = r#"{"email":"New@Example.com","initials":"NU","password":"Passw0rd1"}"#;

    let answer = send_to(&app, request(Method::POST, "/api/users", Some(body))).await;

    assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
    assert!(answer.body.contains("\"email\":\"new@example.com\""));
    assert!(!answer.body.contains("Passw0rd1"));
    assert_eq!(registrations.emails(), ["new@example.com"]);
}

#[tokio::test]
async fn a_registration_of_a_taken_address_over_rest_answers_422() {
    let registrations = Arc::new(InMemoryRegistrations::new());
    let mut adapters = registered(&registrations);
    adapters.users = Arc::new(
        InMemoryUsers::new()
            .with(record(SIGNED_IN, "user-1"))
            .with(record(OWNER, "owner@example.com")),
    );
    let app = router(adapters, &config("test")).unwrap();
    let body = r#"{"email":"owner@example.com","initials":"NU","password":"Passw0rd1"}"#;

    let answer = send_to(&app, request(Method::POST, "/api/users", Some(body))).await;

    assert_eq!(answer.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        answer
            .body
            .contains("This email address is already registered")
    );
    assert_eq!(registrations.emails(), Vec::<String>::new());
}

#[tokio::test]
async fn a_registration_over_graphql_returns_the_user_and_stores_it() {
    let registrations = Arc::new(InMemoryRegistrations::new());
    let app = router(registered(&registrations), &config("test")).unwrap();
    let query = r#"mutation { createUser(input: {email: \"gql@example.com\", initials: \"GQ\", password: \"Passw0rd1\", clientMutationId: \"7\"}) { user { email initials confirmed } clientMutationId } }"#;
    let body = format!(r#"{{"query":"{query}"}}"#);

    let answer = send_to(&app, request(Method::POST, "/api/graphql", Some(&body))).await;

    assert_eq!(answer.status, StatusCode::OK);
    assert!(
        answer.body.contains("\"clientMutationId\":\"7\""),
        "{}",
        answer.body
    );
    assert!(answer.body.contains("\"confirmed\":false"));
    assert_eq!(registrations.emails(), ["gql@example.com"]);
}

#[tokio::test]
async fn the_accept_header_picks_the_representation_of_a_user_read() {
    let app = router(with_users(), &config("test")).unwrap();
    let path = format!("/api/users/{OWNER}");
    let mut statuses = Vec::new();

    for accept in [
        "application/ld+json",
        "application/ld+json;q=0.5, */json;q=0.9; foo=1, text/html;q=x",
        "text/html",
        "*/json",
    ] {
        let mut asked = request_as(OWNER, Method::GET, &path, None);
        asked
            .headers_mut()
            .insert(header::ACCEPT, accept.parse().unwrap());
        let answer = send_to(&app, asked).await;
        statuses.push((
            answer.status.as_u16(),
            answer.headers.get(header::CONTENT_TYPE).cloned(),
        ));
    }

    assert_eq!(
        statuses
            .iter()
            .map(|(status, _)| *status)
            .collect::<Vec<_>>(),
        [200, 200, 406, 200]
    );
    assert_eq!(
        statuses
            .first()
            .and_then(|(_, kind)| kind.as_ref())
            .unwrap(),
        "application/ld+json; charset=utf-8"
    );
}

#[test]
fn the_registration_input_of_graphql_is_parsed_from_a_value() {
    use async_graphql::{InputType as _, Value};
    use user_application::graphql::create_user::CreateUserInput;

    let object = Value::from_json(serde_json::json!({
        "email": "a@example.com",
        "initials": "AB",
        "password": "Passw0rd1"
    }))
    .unwrap();

    assert_eq!(
        CreateUserInput::parse(Some(object)).unwrap().email,
        "a@example.com"
    );
}

fn confirmable(confirmations: &Arc<InMemoryConfirmations>) -> Adapters {
    let mut adapters = with_users();
    adapters.confirmations = Arc::<InMemoryConfirmations>::clone(confirmations);
    adapters
}

fn token_of_owner(secret: &str, times_sent: u32, allowed_secs: u64) -> ConfirmationToken {
    let at = |seconds| {
        SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(seconds))
            .unwrap()
    };
    ConfirmationToken {
        token_hash: Sha256TokenHash::new().digest(secret),
        user_id: Uuid::parse(OWNER).unwrap(),
        email: "owner@example.com".to_owned(),
        times_sent,
        allowed_to_send_after: at(allowed_secs),
        expires_at: at(86_400),
    }
}

#[tokio::test]
async fn a_confirmation_over_rest_consumes_the_token_and_a_second_one_is_404() {
    let confirmations = Arc::new(InMemoryConfirmations::new().with(token_of_owner("secret", 1, 0)));
    let app = router(confirmable(&confirmations), &config("test")).unwrap();
    let body = r#"{"token":"secret"}"#;
    let patch = || {
        let mut request = request(Method::PATCH, "/api/users/confirm", Some(body));
        request.headers_mut().insert(
            header::CONTENT_TYPE,
            "application/merge-patch+json".parse().unwrap(),
        );
        request
    };

    let first = send_to(&app, patch()).await;
    let second = send_to(&app, patch()).await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(second.status, StatusCode::NOT_FOUND);
    assert!(second.body.contains("Token not found"), "{}", second.body);
    assert_eq!(confirmations.consumed().len(), 1);
}

#[tokio::test]
async fn a_confirmation_over_graphql_returns_the_confirmed_user() {
    let confirmations = Arc::new(InMemoryConfirmations::new().with(token_of_owner("secret", 1, 0)));
    let app = router(confirmable(&confirmations), &config("test")).unwrap();
    let query =
        r#"mutation { confirmUser(input: {token: \"secret\"}) { user { email confirmed } } }"#;
    let body = format!(r#"{{"query":"{query}"}}"#);

    let answer = send_to(&app, request(Method::POST, "/api/graphql", Some(&body))).await;

    assert!(
        answer.body.contains("\"confirmed\":true"),
        "{}",
        answer.body
    );
    assert_eq!(confirmations.consumed().len(), 1);
}

#[tokio::test]
async fn a_resend_over_rest_replaces_the_token_and_the_next_one_is_429() {
    let confirmations = Arc::new(InMemoryConfirmations::new());
    let app = router(confirmable(&confirmations), &config("test")).unwrap();
    let path = format!("/api/users/{OWNER}/resend-confirmation-email");

    let first = send_to(&app, request_as(OWNER, Method::POST, &path, None)).await;
    let second = send_to(&app, request_as(OWNER, Method::POST, &path, None)).await;
    let other = send_to(&app, request_as(OTHER, Method::POST, &path, None)).await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        second
            .body
            .contains("Cannot send new email till 1970-01-01T00:01:00+00:00"),
        "{}",
        second.body
    );
    assert_eq!(other.status, StatusCode::FORBIDDEN);
    assert_eq!(confirmations.replacements().len(), 1);
}

#[tokio::test]
async fn a_resend_over_graphql_returns_the_user_and_then_the_retry_moment() {
    let confirmations = Arc::new(InMemoryConfirmations::new());
    let app = router(confirmable(&confirmations), &config("test")).unwrap();
    let query = format!(
        r#"mutation {{ resendEmailToUser(input: {{id: \"/api/users/{OWNER}\"}}) {{ user {{ email }} }} }}"#
    );
    let body = format!(r#"{{"query":"{query}"}}"#);
    let send = || request_as(OWNER, Method::POST, "/api/graphql", Some(&body));

    let first = send_to(&app, send()).await;
    let second = send_to(&app, send()).await;

    assert!(first.body.contains("owner@example.com"), "{}", first.body);
    assert!(
        second.body.contains("CONFIRMATION_RESEND_TOO_SOON"),
        "{}",
        second.body
    );
    assert!(
        second
            .body
            .contains("\"retryAt\":\"1970-01-01T00:01:00+00:00\""),
        "{}",
        second.body
    );
}
