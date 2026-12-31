//! The world of a scenario: a fresh database, a fresh fake clock, fresh fakes, the injected faults
//! and the last response. A new application instance is built for every request; the database,
//! the clock and the fakes live as long as the scenario.

use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::str::FromStr as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use tokio::sync::OnceCell;
use tokio::time::Instant;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request, header};
use clap::Parser as _;
use health_check_domain::Dependency;
use http_body_util::BodyExt as _;
use oauth_application::authorize_endpoint::consent::{
    AuthorizationConsent, DeniedConsent, ImplicitConsent,
};
use serde_json::Value;
use service::bootstrap::{Adapters, AvatarPorts, router_with_consent};
use service::cli::{Cli, Command};
use service::config::Config;
use service::config::read::Secret;
use sha2::{Digest as _, Sha256};
use shared_application::rate_limit::InMemoryBuckets;
use shared_domain::Clock;
use shared_domain::port::kv::KeyValueStore;
use shared_domain::port::mail::RenderedMail;
use shared_domain::port::rate_limit::TokenBucketStore;
use shared_infrastructure::persistence::{MIGRATOR, connect_lazy};
use sqlx::error::DatabaseError;
use sqlx::postgres::PgConnectOptions;
use sqlx::{AssertSqlSafe, ConnectOptions as _, Connection as _, PgConnection};
use test_support::clock::FakeClock;
use test_support::flags::FakeFlags;
use test_support::keys::{jwt_private_key_file, jwt_public_key_file};
use test_support::kv::FakeKeyValueStore;
use test_support::mailer::FakeMailer;
use test_support::object_store::FakeObjectStore;
use test_support::probe::StubProbe;
use test_support::provider::FakeProvider;
use tower::ServiceExt as _;
use user_domain::user::normalize_email;
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::users::PgUserRepository;

use crate::steps::auth::{claims, sign};
use crate::steps::avatar::AvatarScenario;
use crate::steps::graphql_auth::GraphqlScenario;
use crate::steps::oauth::OAuthScenario;
use crate::steps::passkey::registration::RegistrationScenario;
use crate::steps::passkey_sign_in::PasskeySignInScenario;
use crate::steps::password_reset::PasswordResetScenario;
use crate::steps::session::SessionScenario;
use crate::steps::sign_in::SignInScenario;
use crate::steps::social::{SocialScenario, providers};
use crate::steps::token_refresh::TokenRefreshScenario;

/// Counter that makes the database names of the scenarios of one process unique.
static DATABASES: AtomicUsize = AtomicUsize::new(0);

/// The token that stands for the remembered id in paths, doc strings and string arguments.
const ID_TOKEN: &str = "{id}";

/// The instant every scenario starts at: 2025-01-01T00:00:00Z.
const START: Duration = Duration::from_hours(482_136);

/// A request that a step sends as it is: its bytes, and whether it presents the signed-in user.
#[derive(Debug)]
pub(crate) struct Outgoing<'a> {
    pub(crate) method: &'a str,
    pub(crate) path: &'a str,
    pub(crate) content_type: Option<&'a str>,
    pub(crate) body: Vec<u8>,
    pub(crate) signed_in: bool,
}

impl<'a> Outgoing<'a> {
    /// A request of the signed-in user.
    pub(crate) const fn signed_in(method: &'a str, path: &'a str, body: Vec<u8>) -> Self {
        Self {
            method,
            path,
            content_type: None,
            body,
            signed_in: true,
        }
    }

    /// A request without a body that presents no user.
    pub(crate) const fn anonymous(method: &'a str, path: &'a str) -> Self {
        Self {
            method,
            path,
            content_type: None,
            body: Vec::new(),
            signed_in: false,
        }
    }

    /// The same request with a `Content-Type`.
    pub(crate) const fn with_content_type(mut self, content_type: &'a str) -> Self {
        self.content_type = Some(content_type);
        self
    }
}

/// What the last request answered.
#[derive(Debug)]
pub(crate) struct Reply {
    /// The milliseconds the application took to answer.
    pub(crate) elapsed_ms: f64,
    pub(crate) status: u16,
    pub(crate) headers: HeaderMap,
    pub(crate) body: String,
    /// The body as it arrived, for the answers that are not text.
    pub(crate) bytes: Vec<u8>,
}

impl Reply {
    /// The body as JSON, `Null` when it is not JSON.
    pub(crate) fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }

    /// The values of the header `name`, in the order sent.
    pub(crate) fn header_values(&self, name: &str) -> Vec<&str> {
        self.headers
            .get_all(name)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect()
    }
}

/// The user a scenario signed in as: the account that the access token names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Principal {
    pub(crate) email: Option<String>,
    pub(crate) id: Option<String>,
    pub(crate) role: Option<String>,
    /// The scopes of a service token; `None` is the scope that the batch endpoint needs.
    pub(crate) scopes: Option<Vec<String>>,
}

/// The owner of the sessions that forged tokens name, a user that no scenario signs in as.
const FORGED_TOKENS_USER: &str = "e2e-forged-tokens";

/// The account that the forged tokens of the steps name as their subject.
const FORGED_ACCOUNT: &str = "0194a2b4-6c1e-7d3a-9f21-5b8c4d2e1a07";

/// The session every signed-in scenario user holds.
const SESSION_ID: &str = "e2e-session";

impl Principal {
    /// The access token that stands for the principal at `now` (seconds since the epoch): the id,
    /// else the e-mail, else the role names the subject, as the PHP resolver reads it.
    pub(crate) fn token(&self, now: u64) -> String {
        let role = self.role.as_deref().unwrap_or("ROLE_USER");
        let mut payload = claims(self.subject(), &self.session_id(), &[role], now);
        if role == "ROLE_SERVICE" {
            // The access token of a client_credentials grant lists its scopes; the default one
            // is what a service needs to register users in a batch.
            payload["scopes"] = self
                .scopes
                .clone()
                .unwrap_or_else(|| vec!["users:create".to_owned()])
                .into();
        }
        sign(&payload)
    }

    fn subject(&self) -> &str {
        let role = self.role.as_deref().unwrap_or("ROLE_USER");
        self.id.as_deref().or(self.email.as_deref()).unwrap_or(role)
    }

    /// The session of the token of this principal: one per subject, so that signing one user out
    /// leaves the others signed in.
    pub(crate) fn session_id(&self) -> String {
        format!("{SESSION_ID}-{}", self.subject())
    }
}

/// The fresh fakes of a scenario, built around its fake clock.
#[derive(Debug)]
#[expect(
    dead_code,
    reason = "the stories that add the ports (2.4 to 2.8) wire the fakes into the adapters and read them in their steps"
)]
pub(crate) struct Fakes {
    pub(crate) clock: Arc<FakeClock>,
    pub(crate) kv: Arc<FakeKeyValueStore>,
    pub(crate) mailer: Arc<FakeMailer>,
    pub(crate) object_store: Arc<FakeObjectStore>,
    pub(crate) provider: Arc<FakeProvider>,
    pub(crate) flags: Arc<FakeFlags>,
}

impl Default for Fakes {
    fn default() -> Self {
        let clock = Arc::new(FakeClock::at(
            SystemTime::UNIX_EPOCH
                .checked_add(START)
                .expect("the start is a valid instant"),
        ));
        Self {
            kv: Arc::new(FakeKeyValueStore::new(Arc::<FakeClock>::clone(&clock))),
            clock,
            mailer: Arc::new(FakeMailer::new()),
            object_store: Arc::new(FakeObjectStore::new()),
            provider: Arc::new(FakeProvider::new()),
            flags: Arc::new(FakeFlags::new()),
        }
    }
}

/// The request a scenario is still putting together: the `Given` steps fill it and the `When`
/// sends it.
#[derive(Debug, Default)]
pub(crate) struct Draft {
    /// The JSON body of a REST request, used when the `When` step carries none.
    pub(crate) body: Option<String>,
    /// The language asked for, as the `Accept-Language` header.
    pub(crate) language: Option<String>,
    /// The `GraphQL` mutation field and its arguments, such as `createUser(input: {...})`.
    pub(crate) mutation: Option<String>,
    /// The selection of the `GraphQL` operation.
    pub(crate) selection: Vec<String>,
    /// The `GraphQL` query field and its arguments, such as `user(id: "...")`; it wins over
    /// the mutation when a step put both together.
    pub(crate) query: Option<String>,
    /// The values that the user of the answer must carry for the fields the scenario selected.
    pub(crate) expected: Vec<(String, String)>,
    /// The id of a user and the password hash that a step remembered for it.
    pub(crate) remembered_hash: Option<(String, String)>,
}

/// One instance per scenario; cucumber builds it with `Default`.
#[derive(Debug, Default, cucumber::World)]
pub(crate) struct AppWorld {
    failing: Vec<Dependency>,
    database: Option<String>,
    reply: Option<Reply>,
    remembered: Option<String>,
    fakes: Fakes,
    principal: Option<Principal>,
    authorization: Option<String>,
    violation: usize,
    pub(crate) oauth: OAuthScenario,
    pub(crate) password_reset: PasswordResetScenario,
    /// The mail that a step looked up last, until another step reads its link.
    pub(crate) mail: Option<RenderedMail>,
    /// The authenticators of the passkey users of the scenario.
    pub(crate) passkey_registration: RegistrationScenario,
    /// The request the `Given` steps are building.
    pub(crate) draft: Draft,
    request_body: Option<String>,
    request_content_type: Option<String>,
    request_headers: Vec<(String, String)>,
    peer: Option<IpAddr>,
    pub(crate) sign_in: SignInScenario,
    pub(crate) social: SocialScenario,
    pub(crate) passkey_sign_in: PasskeySignInScenario,
    pub(crate) token_refresh: TokenRefreshScenario,
    consent_denied: bool,
    pub(crate) avatar: AvatarScenario,
    pub(crate) session: SessionScenario,
    pub(crate) graphql: GraphqlScenario,
    /// The buckets of the in-app rate limiters; a scenario that names a limiter turns them on.
    rate_limits: Option<Arc<InMemoryBuckets>>,
    /// The last request that was delivered, as owned data, so that a step can send it again.
    last_request: Option<SentRequest>,
}

/// A delivered request as owned data.
#[derive(Debug, Clone)]
struct SentRequest {
    method: String,
    path: String,
    content_type: Option<String>,
    body: Vec<u8>,
    signed_in: bool,
}

/// A key of 32 bytes in base64 for the secrets of the second factor.
pub(crate) const TWO_FACTOR_KEY: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";

/// Password-reset requests per hour and address that the scenarios allow.
const PASSWORD_RESET_LIMIT: u32 = 10_000;

/// The origins that may call the API in the scenarios: the local development servers.
const CORS_ALLOW_ORIGIN: &str = r"^https?://(localhost|127\.0\.0\.1)(:[0-9]+)?$";

/// The configuration as the binary reads it from the environment.
pub(crate) fn base_config() -> Config {
    let Command::Serve(args) = Cli::parse_from(["service", "serve", "--app-env", "dev"]).command
    else {
        panic!("`serve` arguments expected");
    };
    let mut config = Config::from_args(args).expect("valid configuration");
    // The production defaults are a few seconds. A scenario must succeed however long the machine
    // needs to open the first connection, so the budgets are long and keep the order the
    // configuration requires (request > probe >= acquire and operation).
    config.database.acquire_timeout = Duration::from_secs(30);
    config.health_probe_timeout = Duration::from_secs(40);
    config.request_timeout = Duration::from_secs(60);
    config.auth.jwt_private_key_file = key_file(&jwt_private_key_file());
    config.auth.jwt_public_key_file = key_file(&jwt_public_key_file());
    config.auth.oauth_private_key_file = key_file(&jwt_private_key_file());
    config.auth.oauth_public_key_file = key_file(&jwt_public_key_file());
    // The development default is an empty key, with which no secret can be encrypted.
    config.auth.two_factor_encryption_key = Secret::new(TWO_FACTOR_KEY);
    config.app.privacy_policy_versions = vec!["2026-12-01".to_owned()];
    // The test environment of the PHP service (`.env.test`) lets the local front ends call the API.
    config.app.cors_allow_origin = CORS_ALLOW_ORIGIN.to_owned();
    // The test environment of PHP allows a thousand password-reset requests per address and hour, and
    // its scenario sends a thousand and expects the next one to be answered; this one allows more.
    for limiter in &mut config.rate_limits.0 {
        if limiter.name == "password_reset" {
            limiter.limit.max_requests = PASSWORD_RESET_LIMIT;
        }
    }
    config
}

/// The text of the path of a key file.
fn key_file(path: &std::path::Path) -> String {
    path.to_str().expect("the key file path is text").to_owned()
}

/// Connection options of the server of `DATABASE_URL`.
fn server_options() -> PgConnectOptions {
    PgConnectOptions::from_str(&base_config().database.url).expect("valid database URL")
}

/// A connection to the server of `DATABASE_URL`, used to create and drop databases.
async fn admin() -> PgConnection {
    server_options()
        .connect()
        .await
        .expect("the database server is reachable")
}

/// Drops every database a killed run left behind (and, with it, any other `e2e_` database: two
/// runs must not share a server at the same time).
pub(crate) async fn drop_leftover_databases() {
    let mut connection = admin().await;
    let names: Vec<String> =
        sqlx::query_scalar("SELECT datname FROM pg_database WHERE datname LIKE 'e2e\\_%'")
            .fetch_all(&mut connection)
            .await
            .expect("list the leftover databases");
    for name in names {
        drop_named(&mut connection, &name).await;
    }
}

/// The name of the template database of this process, migrated once.
static TEMPLATE: OnceCell<String> = OnceCell::const_new();

/// The name of the migrated template database, which the first caller creates and migrates.
///
/// Creating a database from a template needs no other session on the template, so the connection
/// that migrates it is closed before the name is returned. The role of the run owns the template,
/// which is all `CREATE DATABASE ... TEMPLATE` asks of a role that may create databases.
async fn migrated_template() -> &'static str {
    TEMPLATE
        .get_or_init(async || {
            let name = format!("e2e_{}_template", std::process::id());
            let statement = format!("CREATE DATABASE \"{name}\"");
            sqlx::query(AssertSqlSafe(statement))
                .execute(&mut admin().await)
                .await
                .expect("create the template database");
            let mut connection = server_options()
                .database(&name)
                .connect()
                .await
                .expect("connect to the template database");
            MIGRATOR.run(&mut connection).await.expect("migrate");
            connection.close().await.expect("close");
            name
        })
        .await
}

/// Drops the template database, if this process made one.
pub(crate) async fn drop_template_database() {
    if let Some(name) = TEMPLATE.get() {
        drop_named(&mut admin().await, name).await;
    }
}

/// The error code of a refusal for lack of privilege.
const INSUFFICIENT_PRIVILEGE: &str = "42501";

/// How often a drop is tried again when the server refuses to end a backend of the database.
const DROP_ATTEMPTS: u32 = 50;

/// Drops the database `name` and every session on it.
///
/// `WITH (FORCE)` also ends the autovacuum worker that happens to run on the database. That worker
/// belongs to the superuser, so a role without the privilege is refused for as long as it runs:
/// the drop is tried again after a pause, which the short work of the worker needs.
async fn drop_named(connection: &mut PgConnection, name: &str) {
    let statement = format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)");
    for _ in 1..DROP_ATTEMPTS {
        let dropped = sqlx::query(AssertSqlSafe(statement.clone()))
            .execute(&mut *connection)
            .await;
        let refused = dropped.as_ref().err().and_then(|error| {
            error
                .as_database_error()
                .and_then(DatabaseError::code)
                .filter(|code| code == INSUFFICIENT_PRIVILEGE)
        });
        if refused.is_none() {
            dropped.expect("drop the database");
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    sqlx::query(AssertSqlSafe(statement))
        .execute(connection)
        .await
        .expect("drop the database");
}

impl AppWorld {
    /// Marks a dependency as failing: its probe is replaced before the next request.
    pub(crate) fn fail(&mut self, dependency: Dependency) {
        self.failing.push(dependency);
    }

    /// The fakes of the scenario.
    pub(crate) const fn fakes(&self) -> &Fakes {
        &self.fakes
    }

    /// Signs the scenario in as `principal`: later requests present it.
    pub(crate) fn authenticate(&mut self, principal: Principal) {
        self.principal = Some(principal);
    }

    /// The buckets of the rate limiters of the scenario, which the first call turns on: every
    /// later request is counted against them, and the steps fill them beforehand.
    pub(crate) fn rate_limit_buckets(&mut self) -> Arc<InMemoryBuckets> {
        Arc::clone(
            self.rate_limits
                .get_or_insert_with(|| Arc::new(InMemoryBuckets::new())),
        )
    }

    /// The user the scenario is signed in as.
    pub(crate) const fn principal(&self) -> Option<&Principal> {
        self.principal.as_ref()
    }

    /// Presents `value` as the whole `Authorization` header of every later request, whatever the
    /// signed-in user is.
    pub(crate) fn present_authorization(&mut self, value: String) {
        self.authorization = Some(value);
    }

    /// Stops presenting an `Authorization` header that [`Self::present_authorization`] set.
    pub(crate) fn forget_authorization(&mut self) {
        self.authorization = None;
    }

    /// Makes the authorization endpoint refuse every later request, as a resource owner who
    /// denies the access does.
    pub(crate) const fn deny_consent(&mut self) {
        self.consent_denied = true;
    }

    /// Sends `body` as the JSON body of the next request that has none of its own.
    pub(crate) fn set_request_body(&mut self, body: String) {
        // A body drafted by an earlier step would win over this later one.
        self.draft.body = None;
        self.request_body = Some(body);
    }

    /// Sends the next requests that carry a prepared body with `content_type` instead of JSON.
    pub(crate) fn set_request_content_type(&mut self, content_type: &str) {
        self.request_content_type = Some(content_type.to_owned());
    }

    /// Adds a header to every later request.
    pub(crate) fn add_request_header(&mut self, name: &str, value: &str) {
        self.request_headers
            .push((name.to_owned(), value.to_owned()));
    }

    /// Stops sending the header `name`.
    pub(crate) fn remove_request_header(&mut self, name: &str) {
        self.request_headers
            .retain(|(header, _)| !header.eq_ignore_ascii_case(name));
    }

    /// Presents `cookie` (a `name=value` pair) as the only `Cookie` header of every later request.
    pub(crate) fn set_request_cookie(&mut self, cookie: &str) {
        self.request_headers
            .retain(|(name, _)| !name.eq_ignore_ascii_case("cookie"));
        self.add_request_header("cookie", cookie);
    }

    /// Makes every later request come from the peer `address`.
    pub(crate) const fn set_peer(&mut self, address: IpAddr) {
        self.peer = Some(address);
    }

    /// A connection to the database of the scenario, which is created on first use.
    pub(crate) async fn connect(&mut self) -> PgConnection {
        let url = self.database_url().await;
        PgConnection::connect(&url)
            .await
            .expect("the scenario database is reachable")
    }

    /// The index of the next violation to check; every call moves to the next one.
    pub(crate) const fn next_violation(&mut self) -> usize {
        let index = self.violation;
        self.violation = self.violation.saturating_add(1);
        index
    }

    /// The seconds since the epoch on the clock of the scenario.
    pub(crate) fn now(&self) -> u64 {
        self.fakes
            .clock
            .now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_secs()
    }

    /// The last response, when a request was sent.
    pub(crate) fn last_reply(&self) -> Option<&Reply> {
        self.reply.as_ref()
    }

    /// The last response.
    pub(crate) fn reply(&self) -> &Reply {
        self.reply.as_ref().expect("a request was sent")
    }

    /// Replaces the `{id}` token by the remembered id.
    pub(crate) fn substitute(&self, text: &str) -> String {
        self.remembered
            .as_deref()
            .map_or_else(|| text.to_owned(), |id| text.replace(ID_TOKEN, id))
    }

    /// Creates the scenario database on first use and returns its URL.
    ///
    /// The database is a copy of the migrated template, so it is as fresh and as migrated as one
    /// that the migrations ran on, and no scenario shares it with another.
    pub(crate) async fn database_url(&mut self) -> String {
        if self.database.is_none() {
            let template = migrated_template().await;
            let name = format!(
                "e2e_{}_{}",
                std::process::id(),
                DATABASES.fetch_add(1, Ordering::SeqCst)
            );
            let statement = format!("CREATE DATABASE \"{name}\" TEMPLATE \"{template}\"");
            sqlx::query(AssertSqlSafe(statement))
                .execute(&mut admin().await)
                .await
                .expect("create the scenario database from the template");
            self.database = Some(name);
        }
        url_with_database(self.database.as_deref().expect("created above"))
    }

    /// Drops the scenario database, if the scenario made one.
    pub(crate) async fn drop_database(&mut self) {
        if let Some(name) = self.database.take() {
            drop_named(&mut admin().await, &name).await;
        }
    }

    /// The signed-in principal; one that is known by its e-mail only stands for the account of
    /// that address when the scenario created it, so that the token names its identifier as the
    /// access token of a sign-in does.
    async fn principal_with_id(&mut self) -> Option<Principal> {
        let mut principal = self.principal.clone()?;
        if let (None, Some(email)) = (&principal.id, &principal.email) {
            let mut connection = self.connect().await;
            principal.id = sqlx::query_scalar::<_, String>(
                "SELECT id::text FROM users WHERE normalized_email = $1",
            )
            .bind(normalize_email(email))
            .fetch_optional(&mut connection)
            .await
            .expect("look the account up");
            // An account that no step created is still a user to the services that read the id of
            // the token (the sign-out): the id is derived from the address, as one account's would be.
            if principal.id.is_none() {
                principal.id = Some(derived_id(email));
            }
        }
        Some(principal)
    }

    /// Builds a new application instance and sends one request to it.
    pub(crate) async fn send(
        &mut self,
        method: &str,
        path: &str,
        content_type: Option<&str>,
        body: &str,
    ) {
        let drafted = if body.is_empty() && content_type.is_none() {
            self.draft.body.clone()
        } else {
            None
        };
        let (content_type, body) = drafted.as_deref().map_or((content_type, body), |drafted| {
            (Some("application/json"), drafted)
        });
        let (content_type, body) = match (&self.request_body, body.is_empty()) {
            (Some(prepared), true) => (Some("application/json"), prepared.clone()),
            _ => (content_type, body.to_owned()),
        };
        let body = self.substitute(&body).into_bytes();
        let content_type = match (&self.request_content_type, &self.request_body) {
            (Some(own), Some(_)) => Some(own.clone()),
            _ => content_type.map(str::to_owned),
        };
        let mut outgoing = Outgoing::signed_in(method, path, body);
        outgoing.content_type = content_type.as_deref();
        self.deliver(outgoing).await;
    }

    /// Builds a new application instance and sends one request with the bytes `body`; the request
    /// presents the signed-in user only when `signed_in` is true.
    pub(crate) async fn deliver(&mut self, outgoing: Outgoing<'_>) {
        let Outgoing {
            method,
            path,
            content_type,
            body,
            signed_in,
        } = outgoing;
        self.last_request = Some(SentRequest {
            method: method.to_owned(),
            path: path.to_owned(),
            content_type: content_type.map(str::to_owned),
            body: body.clone(),
            signed_in,
        });
        let url = self.database_url().await;
        if self.authorization.is_some() || self.principal.is_some() {
            open_session(&url, SESSION_ID, FORGED_ACCOUNT).await;
            // As the PHP test contexts do, the account of a forged token exists.
            ensure_account(&url, FORGED_ACCOUNT, "forged-token@example.test").await;
        }
        if let Some(principal) = self.principal_with_id().await {
            // The session belongs to the account the token names, as the session of a sign-in does.
            let owner = principal.id.as_deref().unwrap_or(FORGED_TOKENS_USER);
            open_session(&url, &principal.session_id(), owner).await;
            if principal.role.as_deref() == Some("ROLE_SERVICE") {
                store_service_token(&url, principal.subject(), &principal.session_id()).await;
            }
        }
        let mut config = base_config();
        config.database.url = url;
        if let Some(app_env) = self.graphql.app_env {
            config.app_env = app_env;
        }
        let clock: Arc<dyn Clock> = Arc::<FakeClock>::clone(&self.fakes.clock);
        let kv: Arc<dyn KeyValueStore> = Arc::<FakeKeyValueStore>::clone(&self.fakes.kv);
        let mut adapters = Adapters::connect(&config)
            .expect("production wiring")
            .with_clock(&config, clock)
            .with_social(Arc::clone(&kv), providers())
            .with_lockout_store(&config, kv);
        // The scenarios run without the in-app rate limiters (their own features test them), and
        // read the users straight from the database, as no Valkey runs here.
        adapters.rate_limits = self
            .rate_limits
            .clone()
            .map(|buckets| -> Arc<dyn TokenBucketStore> { buckets });
        let users = Arc::new(PgUserRepository::new(
            connect_lazy(&config.database).expect("a lazy pool"),
        ));
        // The cache of the reads sits on a store that is down, so every read reaches the database.
        adapters.user_cache = CachedUserRepository::new(
            Arc::<PgUserRepository>::clone(&users),
            Arc::new(FakeKeyValueStore::failing(Arc::<FakeClock>::clone(
                &self.fakes.clock,
            ))),
        );
        adapters.users = users;
        // The avatars live in the fake store, which serves them like the local driver.
        config.avatars.storage_driver = "local".to_owned();
        config.avatars.public_base_url = "https://localhost/api/avatars".to_owned();
        adapters.avatars = AvatarPorts::unconnected(
            &config,
            Arc::<FakeObjectStore>::clone(&self.fakes.object_store),
        );
        for dependency in [Dependency::Cache, Dependency::KeyMaterial] {
            adapters = adapters.with_probe(Arc::new(StubProbe::healthy(dependency)));
        }
        for dependency in &self.failing {
            adapters = adapters.with_probe(Arc::new(StubProbe::failing(*dependency)));
        }
        let mut request = Request::builder().method(method).uri(self.substitute(path));
        if let Some(language) = &self.draft.language {
            request = request.header(header::ACCEPT_LANGUAGE, language);
        }
        if let Some(authorization) = &self.authorization {
            request = request.header(header::AUTHORIZATION, authorization);
        } else if let Some(principal) = self.principal_with_id().await.filter(|_| signed_in) {
            request = request.header(
                header::AUTHORIZATION,
                format!("Bearer {}", principal.token(self.now())),
            );
        }
        for (name, value) in &self.request_headers {
            request = request.header(name, value);
        }
        if let Some(content_type) = content_type {
            request = request.header(header::CONTENT_TYPE, content_type);
        }
        let peer = SocketAddr::new(self.peer.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST)), 54_321);
        let mut request = request.body(Body::from(body)).expect("valid request");
        request.extensions_mut().insert(ConnectInfo(peer));
        let consent: Arc<dyn AuthorizationConsent> = if self.consent_denied {
            Arc::new(DeniedConsent)
        } else {
            Arc::new(ImplicitConsent)
        };
        let app = router_with_consent(adapters, &config, consent).expect("assembled router");
        let started = Instant::now();
        let response = app.oneshot(request).await.expect("infallible");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let reply = Reply {
            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
            status,
            headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
            bytes: bytes.to_vec(),
        };
        self.record(&reply);
        self.reply = Some(reply);
    }

    /// The fastest of `samples` answers to the last request: the answer being held counts as the
    /// first, and the request is sent again `samples - 1` times. The answer held afterwards is the
    /// first one. A single answer is noisy (a new application instance and a cold pool each time,
    /// other scenarios running), so a timing check compares the fastest of several.
    pub(crate) async fn fastest_of(&mut self, samples: usize) -> f64 {
        let first = self.reply.take().expect("a request was sent");
        let mut fastest = first.elapsed_ms;
        let request = self.last_request.clone().expect("a request was sent");
        for _ in 1..samples {
            let mut outgoing =
                Outgoing::signed_in(&request.method, &request.path, request.body.clone());
            outgoing.content_type = request.content_type.as_deref();
            outgoing.signed_in = request.signed_in;
            self.deliver(outgoing).await;
            fastest = fastest.min(self.reply().elapsed_ms);
        }
        self.reply = Some(first);
        fastest
    }

    /// Remembers the id of a created resource: the body of a 201.
    fn record(&mut self, reply: &Reply) {
        let json = reply.json();
        let created = if reply.status == 201 {
            json.get("id")
        } else {
            None
        };
        if let Some(id) = created.and_then(Value::as_str) {
            self.remembered = Some(id.to_owned());
        }
    }
}

/// A version 4 identifier made of the digest of `text`, so that the same text names the same user.
fn derived_id(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let mut id = String::new();
    for (index, byte) in digest.iter().take(16).enumerate() {
        let byte = match index {
            6 => byte & 0x0f | 0x40,
            8 => byte & 0x3f | 0x80,
            _ => *byte,
        };
        if matches!(index, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        write!(id, "{byte:02x}").expect("a string takes the text");
    }
    id
}

/// Opens, once, a session that the forged tokens of the steps name, so that the access token of
/// such a request meets an active session as the PHP test context creates one. The session of a signed-in
/// scenario user belongs to its account, any other to a user that no scenario signs in as; a revoked one
/// stays revoked.
async fn open_session(url: &str, session_id: &str, user_id: &str) {
    let options = PgConnectOptions::from_str(url).expect("the scenario database url");
    let mut connection = options
        .connect()
        .await
        .expect("connect to the scenario database");
    sqlx::query(
        "INSERT INTO auth_sessions (id, user_id, ip_address, user_agent, created_at, expires_at, remember_me) \
         VALUES ($1, $2, '127.0.0.1', 'e2e', now(), TIMESTAMPTZ '2100-01-01 00:00:00+00', false) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(session_id)
    .bind(user_id)
    .execute(&mut connection)
    .await
    .expect("open the session");
    connection.close().await.expect("close");
}

/// Stores, once, the OAuth client `client_id` and its access token `token_id`, as the token
/// endpoint leaves them, so that the token of a service passes the check of its record.
async fn store_service_token(url: &str, client_id: &str, token_id: &str) {
    let options = PgConnectOptions::from_str(url).expect("the scenario database url");
    let mut connection = options
        .connect()
        .await
        .expect("connect to the scenario database");
    sqlx::query(
        "INSERT INTO oauth2_clients (identifier, name, grants, active, allow_plain_text_pkce) \
         VALUES ($1, 'e2e service', '[\"client_credentials\"]', TRUE, FALSE) ON CONFLICT DO NOTHING",
    )
    .bind(client_id)
    .execute(&mut connection)
    .await
    .expect("store the client of the token");
    sqlx::query(
        "INSERT INTO oauth2_access_tokens (identifier, expiry, revoked, client) \
         VALUES ($1, TIMESTAMPTZ '2100-01-01 00:00:00+00', FALSE, $2) ON CONFLICT DO NOTHING",
    )
    .bind(token_id)
    .bind(client_id)
    .execute(&mut connection)
    .await
    .expect("store the access token");
    connection.close().await.expect("close");
}

/// Stores the account `id` of `email` unless the scenario has stored it (or the address) already, so that
/// the account of an access token exists as PHP `AccessTokenUserResolver` requires.
async fn ensure_account(url: &str, id: &str, email: &str) {
    let options = PgConnectOptions::from_str(url).expect("the scenario database url");
    let mut connection = options
        .connect()
        .await
        .expect("connect to the scenario database");
    sqlx::query(
        "INSERT INTO users (id, email, normalized_email, initials, password, confirmed, has_password) \
         VALUES ($1::uuid, $2, $3, 'TU', 'not-a-hash', true, true) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(email)
    .bind(normalize_email(email))
    .execute(&mut connection)
    .await
    .expect("store the account of the token");
    connection.close().await.expect("close");
}

/// The URL of database `name` on the server of `DATABASE_URL`: the path segment is replaced.
fn url_with_database(name: &str) -> String {
    let url = base_config().database.url;
    let (server, database) = url.rsplit_once('/').expect("a database name");
    let query = database
        .split_once('?')
        .map_or_else(String::new, |(_, query)| format!("?{query}"));
    format!("{server}/{name}{query}")
}
