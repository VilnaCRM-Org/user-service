//! Valkey with the database as its standby, wired for each of its uses.

use std::sync::Arc;
use std::time::Duration;

use health_check_domain::HealthProbe;
use health_check_infrastructure::ValkeyProbe;
use shared_domain::Metrics;
use shared_domain::port::kv::KeyValueStore;
use shared_domain::port::rate_limit::TokenBucketStore;
use shared_infrastructure::fallback::{
    FallbackBuckets, FallbackKeyValue, GuardedCache, PgFallbackStore, StoreUse, ValkeyGuard,
    declare_metrics as declare_fallback_metrics, standby_settings,
};
use shared_infrastructure::persistence::connect_lazy_as;
use shared_infrastructure::telemetry::PrometheusMetrics;
use shared_infrastructure::valkey::{ValkeySettings, ValkeyStore, declare_metrics};
use user_infrastructure::cache::keys::{BY_EMAIL_TTL, BY_ID_TTL};

use super::BootstrapError;
use super::cache_probe::CacheProbe;
use crate::config::Config;

/// The `Retry-After` hint of an unavailable Valkey.
const VALKEY_RETRY_AFTER: Duration = Duration::from_secs(1);

/// The name of the role of the standby pool in `application_name`.
const STANDBY_ROLE: &str = "web-fallback";

/// The stores of the web process.
pub(super) struct Stores {
    /// The read cache of the users.
    pub(super) cache: Arc<dyn KeyValueStore>,
    /// The failed sign-ins.
    pub(super) lockout: Arc<dyn KeyValueStore>,
    /// The wrong second-factor codes.
    pub(super) second_factor: Arc<dyn KeyValueStore>,
    /// The states of the social sign-in.
    pub(super) social: Arc<dyn KeyValueStore>,
    /// The buckets of the rate limiters.
    pub(super) buckets: Arc<dyn TokenBucketStore>,
    /// The health probe of the cache.
    pub(super) probe: Arc<dyn HealthProbe>,
}

impl Stores {
    /// The stores of `config`, which open no connection yet.
    ///
    /// The breaker is one for the process, also when `VALKEY_LOCKOUT_URL` names another server than
    /// `VALKEY_URL`: five failures in a row of either send both to the database.
    pub(super) fn connect(
        config: &Config,
        registry: &Arc<PrometheusMetrics>,
    ) -> Result<Self, BootstrapError> {
        declare_metrics(registry);
        declare_fallback_metrics(registry);
        let metrics: Arc<dyn Metrics> = Arc::<PrometheusMetrics>::clone(registry);
        let valkey = Arc::new(valkey_store(config, config.valkey.url.clone(), &metrics)?);
        let lockout = Arc::new(valkey_store(
            config,
            config.valkey.lockout_url().to_owned(),
            &metrics,
        )?);
        let pool = connect_lazy_as(&standby_settings(&config.database), STANDBY_ROLE)?;
        let standby = Arc::new(PgFallbackStore::new(pool));
        let guard = Arc::new(ValkeyGuard::new(
            config.valkey.connect_timeout,
            config.valkey.command_timeout,
            Arc::clone(&metrics),
        ));
        let with_standby = |store: &Arc<ValkeyStore>, purpose| -> Arc<dyn KeyValueStore> {
            Arc::new(FallbackKeyValue::new(
                (
                    Arc::<ValkeyStore>::clone(store),
                    Arc::<PgFallbackStore>::clone(&standby),
                ),
                Arc::clone(&guard),
                Arc::clone(&metrics),
                purpose,
                longest_value(config),
            ))
        };
        Ok(Self {
            lockout: with_standby(&lockout, StoreUse::Lockout),
            second_factor: with_standby(&lockout, StoreUse::SecondFactor),
            social: with_standby(&valkey, StoreUse::SocialState),
            buckets: Arc::new(FallbackBuckets::new(
                Arc::<ValkeyStore>::clone(&valkey),
                Arc::<PgFallbackStore>::clone(&standby),
                Arc::clone(&guard),
                Arc::clone(&metrics),
            )),
            probe: Arc::new(CacheProbe::new(
                ValkeyProbe::new(Arc::<ValkeyStore>::clone(&valkey)),
                Arc::clone(&guard),
                standby,
            )),
            cache: Arc::new(GuardedCache::new(
                valkey,
                guard,
                BY_ID_TTL.max(BY_EMAIL_TTL),
            )),
        })
    }
}

/// The Valkey client of `url` with the timeouts of the configuration, which records its calls in
/// `metrics`.
fn valkey_store(
    config: &Config,
    url: String,
    metrics: &Arc<dyn Metrics>,
) -> Result<ValkeyStore, BootstrapError> {
    let ca_pem = config
        .valkey
        .ca_pem()
        .map_err(|(variable, reason)| BootstrapError::ValkeyAuthority { variable, reason })?;
    Ok(ValkeyStore::new(ValkeySettings {
        url,
        connect_timeout: config.valkey.connect_timeout,
        command_timeout: config.valkey.command_timeout,
        retry_after: VALKEY_RETRY_AFTER,
        ca_pem,
    })?
    .with_metrics(Arc::clone(metrics)))
}

/// The longest time that a counter, a lock, a generation or a state lives.
fn longest_value(config: &Config) -> Duration {
    [
        config.auth.lockout_duration,
        config.auth.lockout_attempt_window,
        config.auth.two_factor_lockout_duration,
        config.tokens.social_state_ttl,
    ]
    .into_iter()
    .max()
    .unwrap_or_default()
}
