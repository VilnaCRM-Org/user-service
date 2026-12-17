//! The composition root: the only place where adapters meet use cases (AD-04).
//!
//! [`Adapters`] holds every driven port; [`router`] registers the handlers and builds the
//! application from it, so a test replaces any port by assigning a field or calling
//! [`Adapters::with_probe`].

use std::sync::Arc;

use axum::Router;
use health_check_application::HealthCheckState;
use health_check_application::HealthService;
use health_check_domain::HealthProbe;
use health_check_infrastructure::{CacheProbe, PostgresProbe};
use shared_domain::{
    AuditLog, Clock, CommandBus, EventBus, Metrics, QueryBus, Translator, UuidGenerator,
};
use shared_infrastructure::bus::{
    DuplicateHandler, InMemoryCommandBus, InMemoryEventBus, InMemoryQueryBus,
};
use shared_infrastructure::cache::MokaCache;
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::i18n::{CatalogueLoadError, CatalogueTranslator};
use shared_infrastructure::id::UuidV7Generator;
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::{PrometheusMetrics, TracingAuditLog};

use user_domain::access_token::{AccessTokenIssuer, AccessTokenVerifier};

use crate::config::{AppEnv, Config};
use crate::graphql::schema;
use crate::http::AppState;
use crate::http::router::assemble;

mod access_tokens;

/// Every driven port of the application.
#[derive(Debug)]
pub struct Adapters {
    /// Health probes in the order database, cache.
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
}

impl Adapters {
    /// The production wiring: a lazy connection pool, an in-process cache behind the cache
    /// probe and the in-process event bus.
    ///
    /// Nothing here touches the network; the first connection is made by the first request that
    /// needs it.
    ///
    /// # Errors
    ///
    /// Returns [`BootstrapError::Database`] when the database URL cannot be parsed.
    pub fn connect(config: &Config) -> Result<Self, BootstrapError> {
        let pool = connect_lazy(&config.database)?;
        let cache = Arc::new(MokaCache::new());
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let uuid_generator: Arc<dyn UuidGenerator> = Arc::new(UuidV7Generator);
        let (access_tokens, verifier) =
            access_tokens::access_tokens(config, &clock, &uuid_generator);
        Ok(Self {
            probes: vec![
                Arc::new(PostgresProbe::new(pool)),
                Arc::new(CacheProbe::new(cache)),
            ],
            event_bus: event_bus(),
            clock,
            uuid_generator,
            metrics: Arc::new(PrometheusMetrics::new()),
            audit: Arc::new(TracingAuditLog::new(config.app.secret.expose())),
            access_tokens,
            verifier,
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
#[expect(
    clippy::unnecessary_wraps,
    reason = "the registrations of the feature stories end in `?`, which this signature carries"
)]
const fn register_queries(bus: InMemoryQueryBus) -> Result<InMemoryQueryBus, BootstrapError> {
    Ok(bus)
}

/// Registers every handler, builds the command and query buses, the state, the `GraphQL` schema
/// and the router with its middleware.
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a message has two handlers.
pub fn router(adapters: Adapters, config: &Config) -> Result<Router, BootstrapError> {
    let commands: Arc<dyn CommandBus> = Arc::new(register_commands(InMemoryCommandBus::new())?);
    let queries: Arc<dyn QueryBus> = Arc::new(register_queries(InMemoryQueryBus::new())?);
    let service = HealthService::new(adapters.probes, config.health_probe_timeout);
    let health_check = HealthCheckState {
        service: Arc::new(service),
    };
    let metrics: Arc<dyn Metrics> = adapters.metrics;
    let translator: Arc<dyn Translator> = Arc::new(CatalogueTranslator::embedded()?);
    let schema = schema::builder_for(config.app_env != AppEnv::Prod)
        .data(Arc::clone(&translator))
        .data(commands)
        .data(queries)
        .data(adapters.clock)
        .data(adapters.uuid_generator)
        .data(adapters.event_bus)
        .data(Arc::clone(&metrics))
        .data(Arc::clone(&adapters.audit))
        .finish();
    let state = AppState {
        health_check,
        metrics,
        audit: adapters.audit,
        translator,
        verifier: adapters.verifier,
    };
    Ok(assemble(&state, schema, config))
}

#[cfg(test)]
mod tests;
