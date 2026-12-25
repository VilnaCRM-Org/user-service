//! The limits on what clients can ask of a running service: mutations per GraphQL document, open
//! connections and password checks of one client at once.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::{Value, json};
use shared_domain::UuidGenerator as _;
use shared_infrastructure::id::UuidV7Generator;
use sqlx::PgPool;

use crate::support::{Answer, Scratch, Server, database_url, serve, stack_with};

fn mutations(count: usize) -> String {
    let fields: Vec<String> = (0..count)
        .map(|index| format!("m{index}: createHealthCheck(input: {{}}) {{ clientMutationId }}"))
        .collect();
    json!({ "query": format!("mutation {{ {} }}", fields.join(" ")) }).to_string()
}

fn graphql(server: &Server, body: &str) -> Value {
    let headers = [("content-type", "application/json")];
    let answer = server.request("POST", "/api/graphql", &headers, body);
    assert_eq!(answer.status, 200, "{}", answer.body);
    serde_json::from_str(&answer.body).unwrap()
}

async fn server(scratch: &Scratch, pool: &PgPool, extra: &[(&'static str, &str)]) -> Server {
    let owned = stack_with(&database_url(pool).await);
    let mut variables: Vec<(&str, &str)> = owned
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    variables.extend_from_slice(&NO_RATE_LIMITS);
    variables.extend_from_slice(extra);
    serve(scratch, &variables)
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_document_over_the_mutation_limit_runs_nothing(pool: PgPool) {
    let scratch = Scratch::new();
    let server = server(&scratch, &pool, &[]).await;

    let allowed = graphql(&server, &mutations(10));
    let refused = graphql(&server, &mutations(11));

    assert!(allowed["errors"].is_null(), "{allowed}");
    assert!(allowed["data"]["m9"].is_object(), "{allowed}");
    assert!(refused["data"].is_null(), "{refused}");
    assert_eq!(
        refused["errors"][0]["extensions"],
        json!({ "code": "TOO_MANY_MUTATIONS", "status": 400 })
    );
    assert_eq!(
        refused["errors"][0]["message"],
        "A request may hold at most 10 mutations."
    );
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn the_mutation_limit_is_configurable(pool: PgPool) {
    let scratch = Scratch::new();
    let server = server(&scratch, &pool, &[("GRAPHQL_MAX_ROOT_MUTATIONS", "2")]).await;

    let allowed = graphql(&server, &mutations(2));
    let refused = graphql(&server, &mutations(3));

    assert!(allowed["errors"].is_null(), "{allowed}");
    assert_eq!(
        refused["errors"][0]["extensions"]["code"],
        "TOO_MANY_MUTATIONS"
    );
}

/// Whether the service answered anything on `stream` within `wait`.
fn answered(stream: &mut TcpStream, wait: Duration) -> bool {
    stream.set_read_timeout(Some(wait)).unwrap();
    let mut first = [0_u8; 1];
    matches!(stream.read(&mut first), Ok(1))
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_full_api_listener_accepts_again_when_a_connection_closes(pool: PgPool) {
    let scratch = Scratch::new();
    let server = server(&scratch, &pool, &[("HTTP_MAX_CONNECTIONS", "2")]).await;
    let mut first = server.begin("/ping");
    let _second = server.begin("/ping");
    let mut third = server.begin("/ping");
    write!(third, "\r\n").unwrap();

    let while_full = answered(&mut third, Duration::from_millis(500));
    let alive = server.management_get("/healthz");
    let gauge = server.management_get("/metrics").body;
    write!(first, "\r\n").unwrap();
    let held_one_answers = answered(&mut first, Duration::from_secs(20));
    let after_one_closed = answered(&mut third, Duration::from_secs(20));

    assert!(!while_full);
    assert_eq!((alive.status, alive.body.as_str()), (200, "pong"));
    assert!(
        gauge.contains("\nuser_service_http_open_connections 2\n"),
        "{gauge}"
    );
    assert!(held_one_answers);
    assert!(after_one_closed);
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn an_idle_connection_gives_its_place_back(pool: PgPool) {
    let scratch = Scratch::new();
    let server = server(
        &scratch,
        &pool,
        &[
            ("HTTP_MAX_CONNECTIONS", "1"),
            ("HTTP_HEADER_READ_TIMEOUT", "1s"),
        ],
    )
    .await;
    // A request without `connection: close`: the connection stays open after its answer.
    let mut idle = server.begin_kept_alive("/ping");
    assert!(answered(&mut idle, Duration::from_secs(20)));

    let next = server.get("/ping");

    assert_eq!(next.status, 200);
}

/// Slow enough that requests sent together overlap; the floor keeps a refused sign-in in flight.
const SLOW_SIGN_IN: [(&str, &str); 2] = [
    ("PASSWORD_HASH_MAX_PER_CLIENT", "1"),
    ("PASSWORD_LEGACY_TIMING_FLOOR_MS", "3000"),
];
/// Valkey is shared by the tests, so its limiters must not answer before the cap does.
const NO_RATE_LIMITS: [(&str, &str); 3] = [
    ("SIGNIN_IP_RATE_LIMIT_MAX_REQUESTS", "1000000"),
    ("SIGNIN_EMAIL_RATE_LIMIT_MAX_REQUESTS", "1000000"),
    ("REGISTRATION_RATE_LIMIT_MAX_REQUESTS", "1000000"),
];
const BEHIND_A_GATEWAY: (&str, &str) = ("GATEWAY_TRUSTED_CIDRS", "127.0.0.1/32");

/// Sends the bodies at once, each from the client of its `X-Forwarded-For`, and reads the answers.
fn at_once(server: &Server, path: &str, requests: &[(Option<&str>, String)]) -> Vec<Answer> {
    // Every request is sent before the first answer is read, so that they run at once.
    let mut sent = Vec::new();
    for (client, body) in requests {
        let mut headers = vec![("content-type", "application/json")];
        headers.extend(client.map(|client| ("x-forwarded-for", client)));
        sent.push(server.send_only(path, &headers, body));
    }
    sent.into_iter().map(Answer::read).collect()
}

fn sign_ins<'a>(clients: &[Option<&'a str>]) -> Vec<(Option<&'a str>, String)> {
    clients
        .iter()
        .enumerate()
        .map(|(index, client)| {
            let email = format!("u{index}-{}@example.com", UuidV7Generator.generate());
            let body = json!({ "email": email, "password": "Passw0rd!" });
            (*client, body.to_string())
        })
        .collect()
}

fn statuses(answers: &[Answer]) -> Vec<u16> {
    let mut statuses: Vec<u16> = answers.iter().map(|answer| answer.status).collect();
    statuses.sort_unstable();
    statuses
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn the_password_checks_of_one_client_are_capped(pool: PgPool) {
    let scratch = Scratch::new();
    let extra = [SLOW_SIGN_IN[0], SLOW_SIGN_IN[1], BEHIND_A_GATEWAY];
    let server = server(&scratch, &pool, &extra).await;
    let (one, other) = (Some("203.0.113.7"), Some("203.0.113.8"));

    let answers = at_once(&server, "/api/signin", &sign_ins(&[one, one, one, other]));
    let later = at_once(&server, "/api/signin", &sign_ins(&[one]));

    assert_eq!(statuses(&answers[..3]), [401, 503, 503]);
    assert_eq!(answers[3].status, 401, "{}", answers[3].body);
    let refused = answers.iter().find(|answer| answer.status == 503).unwrap();
    assert!(refused.head.contains("retry-after: 1"), "{}", refused.head);
    assert_eq!(statuses(&later), [401]);
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn requests_of_the_gateway_itself_are_not_capped(pool: PgPool) {
    let scratch = Scratch::new();
    let extra = [SLOW_SIGN_IN[0], SLOW_SIGN_IN[1], BEHIND_A_GATEWAY];
    let server = server(&scratch, &pool, &extra).await;

    let answers = at_once(&server, "/api/signin", &sign_ins(&[None, None, None]));

    assert_eq!(statuses(&answers), [401, 401, 401]);
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_gateway_that_is_not_trusted_does_not_make_all_clients_share_the_cap(pool: PgPool) {
    let scratch = Scratch::new();
    let elsewhere = ("GATEWAY_TRUSTED_CIDRS", "10.0.0.0/8");
    let extra = [SLOW_SIGN_IN[0], SLOW_SIGN_IN[1], elsewhere];
    let server = server(&scratch, &pool, &extra).await;
    let client = Some("203.0.113.7");

    let answers = at_once(&server, "/api/signin", &sign_ins(&[client, client, client]));

    assert_eq!(statuses(&answers), [401, 401, 401]);
}

#[sqlx::test(migrator = "shared_infrastructure::persistence::MIGRATOR")]
async fn a_write_over_the_cap_is_refused_as_unavailable(pool: PgPool) {
    let scratch = Scratch::new();
    let slow_hash = [
        ("PASSWORD_HASH_MAX_PER_CLIENT", "1"),
        ("PASSWORD_HASH_MEMORY_KIB", "32768"),
        ("PASSWORD_HASH_ITERATIONS", "3"),
        BEHIND_A_GATEWAY,
    ];
    let server = server(&scratch, &pool, &slow_hash).await;
    let registrations: Vec<(Option<&str>, String)> = (0..3)
        .map(|index| {
            let body = json!({
                "email": format!("new{index}@example.com"),
                "initials": "AB",
                "password": "Passw0rd1!",
            });
            (Some("203.0.113.7"), body.to_string())
        })
        .collect();

    let answers = at_once(&server, "/api/users", &registrations);

    assert_eq!(statuses(&answers), [201, 503, 503]);
    let refused = answers.iter().find(|answer| answer.status == 503).unwrap();
    assert!(refused.head.contains("retry-after: 1"), "{}", refused.head);
}
