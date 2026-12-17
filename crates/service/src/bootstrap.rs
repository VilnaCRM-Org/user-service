//! The composition root: the only place where adapters meet use cases (AD-04).
//!
//! [`Adapters`] holds every driven port; [`router`] registers the handlers and builds the
//! application from it, so a test replaces any port by assigning a field or calling
//! [`Adapters::with_probe`].

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use health_check_application::HealthCheckState;
use health_check_application::HealthService;
use health_check_domain::HealthProbe;
use health_check_infrastructure::{KafkaProbe, KeyMaterialProbe, PostgresProbe, ValkeyProbe};
use shared_application::rate_limit::{MissingLimit, PendingSessions};
use shared_domain::port::kv::KeyValueStore;
use shared_domain::port::rate_limit::TokenBucketStore;
use shared_domain::{
    AuditLog, Clock, CommandBus, EventBus, Metrics, QueryBus, Translator, UuidGenerator,
};
use shared_infrastructure::bus::{
    DuplicateHandler, InMemoryCommandBus, InMemoryEventBus, InMemoryQueryBus,
};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::i18n::{CatalogueLoadError, CatalogueTranslator};
use shared_infrastructure::id::UuidV7Generator;
use shared_infrastructure::kafka::KrafkaMetadata;
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::{PrometheusMetrics, TracingAuditLog};
use shared_infrastructure::valkey::{InvalidValkeyUrl, ValkeySettings, ValkeyStore};

use user_application::query::get_user::{AvatarUrls, GetUser, GetUserHandler, UserReader};
use user_application::query::list_users::{ListUsers, ListUsersHandler};
use user_application::query::me_user::{MeUser, MeUserHandler};
use user_domain::access_token::{AccessTokenIssuer, AccessTokenVerifier};
use user_domain::user::UserRepository;
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::persistence::users::PgUserRepository;

use crate::config::{AppEnv, Config};
use crate::graphql::schema;
use crate::http::AppState;
use crate::http::rate_limit::{RateLimitState, gate};
use crate::http::router::assemble;
use sign_in::{SignInPorts, StoredPendingSessions, lockout_policy};

mod access_tokens;
pub mod sign_in;

/// Every driven port of the application.
#[derive(Debug)]
pub struct Adapters {
    /// Health probes in the order database, cache, message broker, key material.
    pub probes: Vec<Arc<dyn HealthProbe>>,
    /// Bus the command handlers publish domain events to.
    pub event_bus: Arc<dyn EventBus>,
    /// Source of the current time.
    pub clock: Arc<dyn Clock>,
    /// Source of identifiers.
    pub uuid_generator: Arc<dyn UuidGenerator>,
    /// The registry that records the metrics and that the management listener renders.
    pub metrics: Arc<PrometheusMetrics>,
    /// The `auth_audit` channel.
    pub audit: Arc<dyn AuditLog>,
    /// Signs the access tokens of the sessions.
    pub access_tokens: Arc<dyn AccessTokenIssuer>,
    /// Verifies the access token of every request.
    pub verifier: Arc<dyn AccessTokenVerifier>,
    /// The buckets of the in-app rate limiters; `None` leaves every request unlimited.
    pub rate_limits: Option<Arc<dyn TokenBucketStore>>,
    /// The users, behind their read cache.
    pub users: Arc<dyn UserRepository>,
    /// The ports of the sign-in.
    pub sign_in: SignInPorts,
}

/// The application could not be wired.
#[derive(Debug, thiserror::Error)]
pub enum BootstrapError {
    /// The database settings are invalid.
    #[error("invalid database settings")]
    Database(#[from] sqlx::Error),
    /// A message has two handlers.
    #[error(transparent)]
    DuplicateHandler(#[from] DuplicateHandler),
    /// A message catalogue resource is malformed.
    #[error(transparent)]
    Catalogue(#[from] CatalogueLoadError),
    /// The Valkey URL does not name a server or a Sentinel group.
    #[error(transparent)]
    Valkey(#[from] InvalidValkeyUrl),
    /// The Kafka settings are invalid: the variable and why.
    #[error("invalid Kafka setting {variable}: {reason}")]
    Kafka {
        /// The variable of the setting.
        variable: &'static str,
        /// What is wrong with it; never holds a value.
        reason: String,
    },
    /// A rate limiter has no limit.
    #[error(transparent)]
    RateLimit(#[from] MissingLimit),
}

/// The `Retry-After` hint of an unavailable Valkey.
const VALKEY_RETRY_AFTER: Duration = Duration::from_secs(1);

impl Adapters {
    /// The production wiring: a lazy connection pool, Valkey and Kafka clients that connect on
    /// their first use, the key files and the in-process event bus.
    ///
    /// Nothing here touches the network; the first connection is made by the first request or
    /// probe that needs it.
    ///
    /// # Errors
    ///
    /// Returns [`BootstrapError::Database`], [`BootstrapError::Valkey`] or
    /// [`BootstrapError::Kafka`] when the URL or the settings of the dependency are unusable.
    pub fn connect(config: &Config) -> Result<Self, BootstrapError> {
        let pool = connect_lazy(&config.database)?;
        let valkey = Arc::new(ValkeyStore::new(ValkeySettings {
            url: config.valkey.url.clone(),
            connect_timeout: config.valkey.connect_timeout,
            command_timeout: config.valkey.command_timeout,
            retry_after: VALKEY_RETRY_AFTER,
            ca_pem: None,
        })?);
        let users = CachedUserRepository::new(
            Arc::new(PgUserRepository::new(pool.clone())),
            Arc::<ValkeyStore>::clone(&valkey),
        );
        let kv = Arc::<ValkeyStore>::clone(&valkey);
        let lockout_store: Arc<dyn KeyValueStore> = Arc::new(ValkeyStore::new(ValkeySettings {
            url: config.valkey.lockout_url().to_owned(),
            connect_timeout: config.valkey.connect_timeout,
            command_timeout: config.valkey.command_timeout,
            retry_after: VALKEY_RETRY_AFTER,
            ca_pem: None,
        })?);
        let sign_in = SignInPorts::new(pool.clone(), lockout_store, lockout_policy(config));
        let buckets: Arc<dyn TokenBucketStore> = valkey;
        let kafka = config
            .kafka
            .client()
            .map_err(|(variable, reason)| BootstrapError::Kafka { variable, reason })?;
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let uuid_generator: Arc<dyn UuidGenerator> = Arc::new(UuidV7Generator);
        let (access_tokens, verifier) =
            access_tokens::access_tokens(config, &clock, &uuid_generator);
        Ok(Self {
            probes: vec![
                Arc::new(PostgresProbe::new(pool)),
                Arc::new(ValkeyProbe::new(kv)),
                Arc::new(KafkaProbe::new(Arc::new(KrafkaMetadata::new(kafka)))),
                Arc::new(KeyMaterialProbe::new(key_files(config))),
            ],
            event_bus: event_bus(),
            clock,
            uuid_generator,
            metrics: Arc::new(PrometheusMetrics::new()),
            audit: Arc::new(TracingAuditLog::new(config.app.secret.expose())),
            access_tokens,
            verifier,
            rate_limits: Some(buckets),
            users: Arc::new(users),
            sign_in,
        })
    }

    /// Replaces the clock; the access-token issuer and verifier follow it, so that a test that
    /// moves the clock moves the lifetime of the tokens with it.
    #[must_use]
    pub fn with_clock(mut self, config: &Config, clock: Arc<dyn Clock>) -> Self {
        let (access_tokens, verifier) =
            access_tokens::access_tokens(config, &clock, &self.uuid_generator);
        self.access_tokens = access_tokens;
        self.verifier = verifier;
        self.clock = clock;
        self
    }

    /// Keeps the lockout counters in `store`, which a test replaces by a store of its clock.
    #[must_use]
    pub fn with_lockout_store(mut self, config: &Config, store: Arc<dyn KeyValueStore>) -> Self {
        self.sign_in = self.sign_in.with_lockout_store(store, config);
        self
    }

    /// Replaces the probe of the same dependency; the order and the other probes are kept.
    #[must_use]
    pub fn with_probe(mut self, probe: Arc<dyn HealthProbe>) -> Self {
        let dependency = probe.dependency();
        let position = self
            .probes
            .iter()
            .position(|slot| slot.dependency() == dependency);
        if let Some(slot) = position.and_then(|index| self.probes.get_mut(index)) {
            *slot = probe;
        }
        self
    }
}

/// The mounted key files that readiness requires to be readable: the keys of the access tokens and
/// of the OAuth authorization server.
fn key_files(config: &Config) -> Vec<PathBuf> {
    [
        &config.auth.jwt_private_key_file,
        &config.auth.jwt_public_key_file,
        &config.auth.oauth_private_key_file,
        &config.auth.oauth_public_key_file,
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect()
}

/// The in-process event bus; a feature story registers its subscribers here.
#[must_use]
pub fn event_bus() -> Arc<dyn EventBus> {
    Arc::new(InMemoryEventBus::new())
}

/// Registers the command handlers of every area; a feature story adds one line here.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the registrations of the feature stories end in `?`, which this signature carries"
)]
const fn register_commands(bus: InMemoryCommandBus) -> Result<InMemoryCommandBus, BootstrapError> {
    Ok(bus)
}

/// Registers the query handlers of every area; a feature story adds one line here.
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a query has two handlers.
fn register_queries(
    bus: InMemoryQueryBus,
    users: &UserReader,
) -> Result<InMemoryQueryBus, BootstrapError> {
    Ok(bus
        .register::<GetUser, _>(GetUserHandler::new(users.clone()))?
        .register::<ListUsers, _>(ListUsersHandler::new(users.clone()))?
        .register::<MeUser, _>(MeUserHandler::new(users.clone()))?)
}

/// Where the avatars are served from: the public origin, and for the S3 driver the key prefix of
/// the bucket, which is part of the URL path.
fn avatar_urls(config: &Config) -> AvatarUrls {
    let prefix = if config.avatars.storage_driver == "s3" {
        config.avatars.s3_prefix.as_str()
    } else {
        ""
    };
    AvatarUrls::new(&config.avatars.public_base_url, prefix)
}

/// The rate limiters over `store`, when the adapters have one.
fn rate_limit_state(
    store: Option<Arc<dyn TokenBucketStore>>,
    clock: &Arc<dyn Clock>,
    config: &Config,
    pending: Arc<dyn PendingSessions>,
) -> Result<Option<RateLimitState>, BootstrapError> {
    store
        .map(|store| {
            let gate = gate(store, Arc::clone(clock), &config.rate_limits, pending)?;
            Ok(RateLimitState {
                gate: Arc::new(gate),
                max_body: config.max_body_bytes,
            })
        })
        .transpose()
}

/// Registers every handler, builds the command and query buses, the state, the `GraphQL` schema
/// and the router with its middleware.
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a message has two handlers.
pub fn router(adapters: Adapters, config: &Config) -> Result<Router, BootstrapError> {
    let commands: Arc<dyn CommandBus> = Arc::new(register_commands(InMemoryCommandBus::new())?);
    let sign_in = sign_in::state(&adapters, config);
    let pending: Arc<dyn PendingSessions> = Arc::new(StoredPendingSessions::new(
        Arc::clone(&adapters.sign_in.sessions),
        Arc::clone(&adapters.clock),
    ));
    let reader = UserReader::new(adapters.users, avatar_urls(config));
    let queries: Arc<dyn QueryBus> = Arc::new(register_queries(InMemoryQueryBus::new(), &reader)?);
    let service = HealthService::new(adapters.probes, config.health_probe_timeout);
    let health_check = HealthCheckState {
        service: Arc::new(service),
    };
    let rate_limit = rate_limit_state(adapters.rate_limits, &adapters.clock, config, pending)?;
    let metrics: Arc<dyn Metrics> = adapters.metrics;
    let translator: Arc<dyn Translator> = Arc::new(CatalogueTranslator::embedded()?);
    let schema = schema::builder_for(config.app_env != AppEnv::Prod)
        .data(Arc::clone(&translator))
        .data(commands)
        .data(Arc::clone(&queries))
        .data(adapters.clock)
        .data(adapters.uuid_generator)
        .data(adapters.event_bus)
        .data(Arc::clone(&metrics))
        .data(Arc::clone(&adapters.audit))
        .data(Arc::clone(&sign_in.handler))
        .finish();
    let state = AppState {
        health_check,
        metrics,
        audit: adapters.audit,
        translator,
        verifier: adapters.verifier,
        rate_limit,
        queries,
        sign_in,
    };
    Ok(assemble(&state, schema, config))
}

#[cfg(test)]
mod tests;
