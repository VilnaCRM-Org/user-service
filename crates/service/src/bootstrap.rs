//! The composition root: the only place where adapters meet use cases (AD-04).
//!
//! [`Adapters`] holds every driven port; [`router`] registers the handlers and builds the
//! application from it, so a test replaces any port by assigning a field or calling
//! [`Adapters::with_probe`].

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use health_check_application::HealthCheckState;
use health_check_application::HealthService;
use health_check_domain::HealthProbe;
use health_check_infrastructure::{CacheProbe, PostgresProbe};
use shared_application::rate_limit::MissingLimit;
use shared_domain::port::rate_limit::TokenBucketStore;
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
use shared_infrastructure::valkey::{InvalidValkeyUrl, ValkeySettings, ValkeyStore};

use crate::config::{AppEnv, Config};
use crate::graphql::schema;
use crate::http::AppState;
use crate::http::rate_limit::{RateLimitState, gate};
use crate::http::router::assemble;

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
    /// The buckets of the in-app rate limiters; `None` leaves every request unlimited.
    pub rate_limits: Option<Arc<dyn TokenBucketStore>>,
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
    /// The Valkey URL of the rate limiters is invalid.
    #[error(transparent)]
    Valkey(#[from] InvalidValkeyUrl),
    /// A rate limiter has no limit.
    #[error(transparent)]
    RateLimit(#[from] MissingLimit),
}

/// The `Retry-After` hint of a request that the rate limiters cannot serve for want of Valkey.
const RATE_LIMIT_RETRY_AFTER: Duration = Duration::from_secs(1);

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
        Ok(Self {
            probes: vec![
                Arc::new(PostgresProbe::new(pool)),
                Arc::new(CacheProbe::new(cache)),
            ],
            event_bus: event_bus(),
            clock: Arc::new(SystemClock),
            uuid_generator: Arc::new(UuidV7Generator),
            metrics: Arc::new(PrometheusMetrics::new()),
            audit: Arc::new(TracingAuditLog::new(config.app.secret.expose())),
            rate_limits: Some(Arc::new(ValkeyStore::new(ValkeySettings {
                url: config.valkey.url.clone(),
                connect_timeout: config.valkey.connect_timeout,
                command_timeout: config.valkey.command_timeout,
                retry_after: RATE_LIMIT_RETRY_AFTER,
                ca_pem: None,
            })?)),
        })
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

/// The rate limiters over `store`, when the adapters have one.
fn rate_limit_state(
    store: Option<Arc<dyn TokenBucketStore>>,
    clock: &Arc<dyn Clock>,
    config: &Config,
) -> Result<Option<RateLimitState>, BootstrapError> {
    store
        .map(|store| {
            let gate = gate(store, Arc::clone(clock), &config.rate_limits)?;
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
    let queries: Arc<dyn QueryBus> = Arc::new(register_queries(InMemoryQueryBus::new())?);
    let service = HealthService::new(adapters.probes, config.health_probe_timeout);
    let health_check = HealthCheckState {
        service: Arc::new(service),
    };
    let rate_limit = rate_limit_state(adapters.rate_limits, &adapters.clock, config)?;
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
        rate_limit,
    };
    Ok(assemble(&state, schema, config))
}

#[cfg(test)]
mod tests;
