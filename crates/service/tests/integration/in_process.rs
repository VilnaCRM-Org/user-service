//! The service assembled in the test process: the production wiring over the compose database,
//! with the ports a test needs to control (clock, lockout store, probes) replaced.
//!
//! A new router is built for every request, as the end-to-end suite does; the database, the clock
//! and the lockout store live as long as the [`Stack`].

use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::{Duration, SystemTime};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::request::Builder;
use axum::http::{HeaderMap, Request, header};
use clap::Parser as _;
use health_check_domain::Dependency;
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use service::bootstrap::{Adapters, AvatarPorts, router};
use service::cli::{Cli, Command};
use service::config::Config;
use service::config::read::Secret;
use shared_domain::Clock;
use shared_domain::port::kv::KeyValueStore;
use shared_domain::port::rate_limit::TokenBucketStore;
use shared_infrastructure::telemetry::JsonLines;
use test_support::clock::FakeClock;
use test_support::keys::{jwt_private_key_file, jwt_public_key_file};
use test_support::kv::FakeKeyValueStore;
use test_support::object_store::FakeObjectStore;
use test_support::probe::StubProbe;
use tokio::sync::oneshot;
use tower::ServiceExt as _;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::format::JsonFields;
use user_domain::social::SocialProviders;
use user_infrastructure::persistence::users::PgUserRepository;

/// The key that seals the TOTP secrets of the tests.
pub(crate) const TWO_FACTOR_KEY: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";

/// The instant a stack starts at: 2025-01-01T00:00:00Z.
const START: Duration = Duration::from_hours(482_136);

static CAPTURED: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Appends to the capture of the test process.
#[derive(Debug, Clone, Copy)]
struct Sink;

impl std::io::Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        CAPTURED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Sink {
    type Writer = Self;

    fn make_writer(&self) -> Self::Writer {
        *self
    }
}

/// Installs the JSON log format of the service on a capture of the whole process, once.
pub(crate) fn capture_logs() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let subscriber = tracing_subscriber::fmt()
            .event_format(JsonLines)
            .fmt_fields(JsonFields::new())
            .with_env_filter(EnvFilter::new("info"))
            .with_writer(Sink)
            .finish();
        tracing::subscriber::set_global_default(subscriber).expect("no subscriber is installed");
    });
}

/// Every line written since the capture started, as the text the process wrote.
pub(crate) fn captured_text() -> String {
    String::from_utf8_lossy(&CAPTURED.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
}

/// The lines of the capture as JSON.
pub(crate) fn captured_lines() -> Vec<Value> {
    captured_text()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// The lines of the `auth_audit` channel.
pub(crate) fn audit_lines() -> Vec<Value> {
    captured_lines()
        .into_iter()
        .filter(|line| line["channel"] == "auth_audit")
        .collect()
}

/// The configuration of the development environment with the key files of the tests.
pub(crate) fn base_config(database_url: &str) -> Config {
    let Command::Serve(args) = Cli::parse_from(["service", "serve", "--app-env", "dev"]).command
    else {
        panic!("`serve` arguments expected");
    };
    let mut config = Config::from_args(args).expect("valid configuration");
    config.database.url = database_url.to_owned();
    config.database.acquire_timeout = Duration::from_secs(30);
    config.health_probe_timeout = Duration::from_secs(40);
    config.request_timeout = Duration::from_secs(60);
    config.auth.password_hash_memory_kib = 8;
    config.auth.password_hash_iterations = 1;
    config.auth.jwt_private_key_file = text_of(&jwt_private_key_file());
    config.auth.jwt_public_key_file = text_of(&jwt_public_key_file());
    config.auth.oauth_private_key_file = text_of(&jwt_private_key_file());
    config.auth.oauth_public_key_file = text_of(&jwt_public_key_file());
    config.auth.two_factor_encryption_key = Secret::new(TWO_FACTOR_KEY);
    config
}

fn text_of(path: &std::path::Path) -> String {
    path.to_str().expect("the path is text").to_owned()
}

/// What the service answered.
#[derive(Debug)]
pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) headers: HeaderMap,
    pub(crate) body: String,
}

impl Reply {
    /// The body as JSON, `Null` when it is none.
    pub(crate) fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

/// One request to the stack.
#[derive(Debug, Default)]
pub(crate) struct Call<'a> {
    pub(crate) method: &'a str,
    pub(crate) path: &'a str,
    pub(crate) bearer: Option<&'a str>,
    pub(crate) body: Option<Value>,
}

/// The method, path and token of `call`.
fn head_of(call: &Call<'_>) -> Builder {
    let mut builder = Request::builder().method(call.method).uri(call.path);
    if let Some(bearer) = call.bearer {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
    }
    builder
}

/// The service over the database of one test.
#[derive(Debug)]
pub(crate) struct Stack {
    pub(crate) config: Config,
    pub(crate) clock: Arc<FakeClock>,
    lockout: Arc<dyn KeyValueStore>,
    rate_limits: Option<Arc<dyn TokenBucketStore>>,
    peer: IpAddr,
    /// What every request carries besides its own headers.
    headers: HeaderMap,
    social: Option<SocialProviders>,
}

impl Stack {
    /// A stack over `database_url` whose lockout counters live in memory.
    pub(crate) fn new(database_url: &str) -> Self {
        let clock = Arc::new(FakeClock::at(
            SystemTime::UNIX_EPOCH
                .checked_add(START)
                .expect("the start is a valid instant"),
        ));
        let lockout: Arc<dyn KeyValueStore> =
            Arc::new(FakeKeyValueStore::new(Arc::<FakeClock>::clone(&clock)));
        Self::with_lockout(database_url, clock, lockout)
    }

    /// A stack whose lockout counters live in `lockout`.
    pub(crate) fn with_lockout(
        database_url: &str,
        clock: Arc<FakeClock>,
        lockout: Arc<dyn KeyValueStore>,
    ) -> Self {
        Self {
            config: base_config(database_url),
            clock,
            lockout,
            rate_limits: None,
            peer: IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)),
            headers: HeaderMap::new(),
            social: None,
        }
    }

    /// The same stack with the rate limiters switched on over `buckets`, as in production; a stack
    /// has none unless a test asks for them.
    pub(crate) fn with_rate_limits(mut self, buckets: Arc<dyn TokenBucketStore>) -> Self {
        self.rate_limits = Some(buckets);
        self
    }

    /// The same stack seen from the client address `peer`.
    pub(crate) fn with_peer(mut self, peer: IpAddr) -> Self {
        self.peer = peer;
        self
    }

    /// The same stack whose requests carry the header `name` with `value`, in place of an earlier
    /// value.
    pub(crate) fn with_header(mut self, name: &'static str, value: &str) -> Self {
        let value = value.parse().expect("a header value");
        self.headers.insert(name, value);
        self
    }

    /// The same stack whose social providers are `providers`, which need no network; the states of
    /// their flows live with the lockout counters.
    pub(crate) fn with_social(mut self, providers: SocialProviders) -> Self {
        self.social = Some(providers);
        self
    }

    /// The same stack with another lockout store, as when the cache comes back.
    pub(crate) fn replace_lockout(&mut self, lockout: Arc<dyn KeyValueStore>) {
        self.lockout = lockout;
    }

    /// Seconds since the epoch on the clock of the stack.
    pub(crate) fn now(&self) -> u64 {
        self.clock
            .now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_secs()
    }

    fn adapters(&self) -> Adapters {
        let clock: Arc<dyn Clock> = Arc::<FakeClock>::clone(&self.clock);
        let mut adapters = Adapters::connect(&self.config)
            .expect("production wiring")
            .with_clock(&self.config, clock)
            .with_lockout_store(&self.config, Arc::clone(&self.lockout));
        adapters.rate_limits.clone_from(&self.rate_limits);
        adapters.users = Arc::new(PgUserRepository::new(adapters.pool.clone()));
        if let Some(providers) = &self.social {
            adapters = adapters.with_social(Arc::clone(&self.lockout), providers.clone());
        }
        let mut avatars = self.config.clone();
        avatars.avatars.storage_driver = "local".to_owned();
        adapters.avatars = AvatarPorts::unconnected(&avatars, Arc::new(FakeObjectStore::new()));
        for dependency in [Dependency::Cache, Dependency::KeyMaterial] {
            adapters = adapters.with_probe(Arc::new(StubProbe::healthy(dependency)));
        }
        adapters
    }

    /// Sends one request to a new router.
    pub(crate) async fn send(&self, call: Call<'_>) -> Reply {
        self.deliver(call, None).await
    }

    /// `GET path` with the cookie `cookie`, as the browser that comes back from a provider does.
    pub(crate) async fn get_with_cookie(&self, path: &str, cookie: &str) -> Reply {
        let call = Call {
            method: "GET",
            path,
            bearer: None,
            body: None,
        };
        self.deliver(call, Some(cookie)).await
    }

    /// Sends `call` with `content`, of which the service gets the head at once and the body only
    /// after `meanwhile` has run: what a slow client can do to the time between the check of the
    /// session and the work of the handler.
    pub(crate) async fn send_held(
        &self,
        call: Call<'_>,
        (content_type, content): (&str, Vec<u8>),
        meanwhile: impl Future<Output = ()>,
    ) -> Reply {
        let (read, reading) = oneshot::channel();
        let (release, released) = oneshot::channel::<()>();
        let body = Body::from_stream(futures_util::stream::once(async move {
            read.send(()).expect("the sender of the body waits");
            released.await.expect("the body is released");
            Ok::<_, Infallible>(content)
        }));
        let builder = head_of(&call).header(header::CONTENT_TYPE, content_type);
        let request = builder.body(body).expect("a valid request");
        let (reply, ()) = tokio::join!(self.respond(request), async {
            reading.await.expect("the handler reads the body");
            meanwhile.await;
            release.send(()).expect("the body is still read");
        });
        reply
    }

    async fn deliver(&self, call: Call<'_>, cookie: Option<&str>) -> Reply {
        let mut builder = head_of(&call);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        let json = call.body.as_ref().map(ToString::to_string);
        if json.is_some() {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
        }
        let body = json.map_or_else(Body::empty, Body::from);
        let request = builder.body(body).expect("a valid request");
        self.respond(request).await
    }

    async fn respond(&self, mut request: Request<Body>) -> Reply {
        request.headers_mut().extend(self.headers.clone());
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(self.peer, 54_321)));
        let app = router(self.adapters(), &self.config).expect("assembled router");
        let response = app.oneshot(request).await.expect("infallible");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("the body")
            .to_bytes();
        Reply {
            status,
            headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    /// `POST path` with a JSON body.
    pub(crate) async fn post(&self, path: &str, body: Value) -> Reply {
        self.send(Call {
            method: "POST",
            path,
            bearer: None,
            body: Some(body),
        })
        .await
    }

    /// A GraphQL operation, with the access token of the signed-in user when there is one.
    pub(crate) async fn graphql(&self, query: &str, bearer: Option<&str>) -> Reply {
        self.send(Call {
            method: "POST",
            path: "/api/graphql",
            bearer,
            body: Some(json!({ "query": query })),
        })
        .await
    }
}
