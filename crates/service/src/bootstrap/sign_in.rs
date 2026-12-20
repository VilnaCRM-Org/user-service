//! The wiring of the sign-in: its driven ports, its handler and the lookup of pending sessions for
//! the rate limiter.

use std::sync::Arc;

use async_trait::async_trait;
use shared_application::rate_limit::PendingSessions;
use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;
use user_application::command::sign_in::{
    CredentialPorts, DUMMY_PASSWORD, SessionPorts, SessionSettings, SignInHandler, TokioDelay,
};
use user_application::http::sign_in::SignInState;
use user_application::http::sign_in::cookie::AuthCookie;
use user_domain::credential::{PasswordHasher, TokenGenerator, TokenHash};
use user_domain::lockout::{LockoutPolicy, LockoutStore};
use user_domain::session::{SessionSignOut, SessionStore};
use user_infrastructure::crypto::{RandomTokenGenerator, Sha256TokenHash};
use user_infrastructure::lockout::KeyValueLockoutStore;
use user_infrastructure::persistence::sessions::PgSessionStore;
use user_infrastructure::persistence::sign_out::PgSessionSignOut;

use super::{Adapters, BootstrapError, argon2_hasher};
use crate::config::Config;
use crate::oauth_revocation::account_revocation;

/// The driven ports of the sign-in.
#[derive(Debug, Clone)]
pub struct SignInPorts {
    /// The sessions, refresh tokens and pending second-factor steps.
    pub sessions: Arc<dyn SessionStore>,
    /// Signs sessions out and writes the event in the same transaction.
    pub sign_out: Arc<dyn SessionSignOut>,
    /// The counters of failed sign-ins.
    pub lockout: Arc<dyn LockoutStore>,
    /// Verifies and hashes passwords.
    pub passwords: Arc<dyn PasswordHasher>,
    /// Creates the secret of a refresh token.
    pub tokens: Arc<dyn TokenGenerator>,
    /// Hashes the secret of a refresh token for storage.
    pub token_hashes: Arc<dyn TokenHash>,
    /// A hash of the dummy password with the configured parameters, made once at startup.
    pub dummy_hash: String,
    /// The least time of a refused sign-in (`PASSWORD_LEGACY_TIMING_FLOOR_MS`); `None` when 0.
    pub timing_floor: Option<std::time::Duration>,
}

/// A hash of the dummy password with the parameters of the environment, which a sign-in of an unknown
/// address checks so that it takes as long as one of a known address.
fn dummy_hash(config: &Config) -> String {
    argon2_hasher(config)
        .hash_now(DUMMY_PASSWORD)
        .unwrap_or_default()
}

/// The timing floor of a refused sign-in as the configuration sets it; `None` for 0.
fn timing_floor(config: &Config) -> Option<std::time::Duration> {
    Some(config.auth.password_legacy_timing_floor).filter(|floor| !floor.is_zero())
}

/// The numbers of the lockout as the configuration sets them.
#[must_use]
pub const fn lockout_policy(config: &Config) -> LockoutPolicy {
    LockoutPolicy {
        max_attempts: config.auth.lockout_max_attempts,
        account_max_attempts: config.auth.lockout_account_max_attempts,
        attempt_window: config.auth.lockout_attempt_window,
        lock_duration: config.auth.lockout_duration,
    }
}

impl SignInPorts {
    /// The ports over `pool` and over `store`, which holds the lockout counters.
    #[must_use]
    pub fn new(pool: PgPool, store: Arc<dyn KeyValueStore>, config: &Config) -> Self {
        Self {
            sessions: Arc::new(PgSessionStore::new(pool.clone())),
            sign_out: Arc::new(
                PgSessionSignOut::new(pool).with_credentials_revocation(account_revocation()),
            ),
            lockout: Arc::new(KeyValueLockoutStore::new(store, lockout_policy(config))),
            passwords: super::password_hasher(config),
            dummy_hash: dummy_hash(config),
            timing_floor: timing_floor(config),
            tokens: Arc::new(RandomTokenGenerator::new()),
            token_hashes: Arc::new(Sha256TokenHash::new()),
        }
    }

    /// The ports over a pool that connects on first use, for a test that never signs in.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Database`] when the database settings are unusable.
    pub fn unconnected(
        config: &Config,
        store: Arc<dyn KeyValueStore>,
    ) -> Result<Self, BootstrapError> {
        Ok(Self::new(connect_lazy(&config.database)?, store, config))
    }

    /// The same ports with the sessions read from `sessions`, which a test replaces.
    #[must_use]
    pub fn with_sessions(mut self, sessions: Arc<dyn SessionStore>) -> Self {
        self.sessions = sessions;
        self
    }

    /// The same ports with the lockout counters in `store`.
    #[must_use]
    pub fn with_lockout_store(mut self, store: Arc<dyn KeyValueStore>, config: &Config) -> Self {
        self.lockout = Arc::new(KeyValueLockoutStore::new(store, lockout_policy(config)));
        self
    }
}

/// The state of the sign-in route: the handler and the lifetime of the cookie.
#[must_use]
pub(super) fn state(adapters: &Adapters, config: &Config) -> SignInState {
    let ports = &adapters.sign_in;
    let handler = SignInHandler::new(
        CredentialPorts {
            users: Arc::clone(&adapters.users),
            passwords: Arc::clone(&ports.passwords),
            lockout: Arc::clone(&ports.lockout),
            dummy_hash: ports.dummy_hash.clone(),
            timing_floor: ports.timing_floor,
            delay: Arc::new(TokioDelay),
        },
        SessionPorts {
            sessions: Arc::clone(&ports.sessions),
            access_tokens: Arc::clone(&adapters.access_tokens),
            tokens: Arc::clone(&ports.tokens),
            hashes: Arc::clone(&ports.token_hashes),
            clock: Arc::clone(&adapters.clock),
            ids: Arc::clone(&adapters.uuid_generator),
        },
        SessionSettings {
            standard_session_ttl: config.auth.standard_session_ttl,
            remember_me_session_ttl: config.auth.remember_me_session_ttl,
            refresh_token_lifetime: config.tokens.refresh_token_ttl,
            pending_two_factor_ttl: config.tokens.pending_two_factor_ttl,
        },
        Arc::clone(&adapters.audit),
    )
    .with_metrics(Arc::<PrometheusMetrics>::clone(&adapters.metrics));
    SignInState {
        handler: Arc::new(handler),
        clock: Arc::clone(&adapters.clock),
        cookie: AuthCookie {
            standard_max_age: config.auth.standard_cookie_max_age,
            remember_me_max_age: config.auth.remember_me_cookie_max_age,
        },
    }
}

/// The user behind a pending two-factor session, read from the session store.
#[derive(Debug)]
pub struct StoredPendingSessions {
    sessions: Arc<dyn SessionStore>,
    clock: Arc<dyn shared_domain::Clock>,
}

impl StoredPendingSessions {
    /// The lookup over `sessions`, which treats a step as gone once `clock` passes its end.
    #[must_use]
    pub fn new(sessions: Arc<dyn SessionStore>, clock: Arc<dyn shared_domain::Clock>) -> Self {
        Self { sessions, clock }
    }
}

#[async_trait]
impl PendingSessions for StoredPendingSessions {
    async fn user_of(&self, session_id: &str) -> Option<String> {
        self.sessions
            .find_pending_two_factor(session_id, self.clock.now())
            .await
            .ok()
            .flatten()
            .map(|pending| pending.user_id)
    }
}

#[cfg(test)]
mod tests;
