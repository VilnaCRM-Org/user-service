//! The wiring of the request for a password reset: its driven ports, its limiter and its handler.

use std::sync::Arc;

use shared_application::rate_limit::MissingLimit;
use shared_domain::port::rate_limit::{BucketSpec, TokenBucketStore};
use shared_domain::{Clock, Metrics};
use shared_infrastructure::persistence::connect_lazy;
use user_application::command::confirm_password_reset::{
    ConfirmPasswordResetHandler, ConfirmPasswordResetPorts,
};
use user_application::command::request_password_reset::{
    RequestPasswordResetHandler, RequestPasswordResetPorts, RequestPasswordResetSettings,
};
use user_application::credential_reset::CredentialResetHooks;
use user_domain::password_reset::PasswordResetLimiter;
use user_infrastructure::crypto::{RandomTokenGenerator, Sha256TokenHash};
use user_infrastructure::password_reset_limiter::{
    BucketPasswordResetLimiter, LIMITER, UnlimitedPasswordResets,
};
use user_infrastructure::persistence::{
    PasskeyCredentialsReset, PgPasswordResetConfirmer, PgPasswordResetStore,
};

use super::{Adapters, BootstrapError, mail_outbox};
use crate::config::Config;
use crate::config::limits::RateLimitsSettings;
use crate::oauth_revocation::OAuthCredentialsReset;
use crate::social_reset::SocialIdentitiesReset;

/// The bytes of a token when the configured length cannot be a count of bytes of this platform.
const DEFAULT_TOKEN_BYTES: usize = 32;

/// How many stores of reset requests may run in the background at once.
const MAX_PENDING_STORES: usize = 256;

/// The limiter of the requests of one address: the `password_reset` bucket of the configuration
/// over `store`, or no limit when the application has no buckets, as for the gate.
///
/// # Errors
///
/// [`MissingLimit`] when there are buckets and the configuration has no limit for the limiter.
pub(super) fn limiter(
    store: Option<&Arc<dyn TokenBucketStore>>,
    limits: &RateLimitsSettings,
    clock: &Arc<dyn Clock>,
) -> Result<Arc<dyn PasswordResetLimiter>, MissingLimit> {
    let Some(store) = store else {
        return Ok(Arc::new(UnlimitedPasswordResets));
    };
    let limit = limits.get(LIMITER).ok_or(MissingLimit(LIMITER))?;
    Ok(Arc::new(BucketPasswordResetLimiter::new(
        Arc::clone(store),
        BucketSpec {
            max_requests: limit.max_requests,
            interval: limit.interval,
        },
        Arc::clone(clock),
    )))
}

/// The handler of the request for a password reset.
///
/// The token store works over the pool of the adapters; without a pool it works over one that
/// connects on first use, so that the handler is built for a test that never reaches it.
///
/// # Errors
///
/// [`BootstrapError::Database`] when the database settings are unusable, and
/// [`BootstrapError::RateLimit`] when the `password_reset` limiter has no limit.
pub(super) fn handler(
    adapters: &Adapters,
    metrics: &Arc<dyn Metrics>,
    config: &Config,
) -> Result<RequestPasswordResetHandler, BootstrapError> {
    let pool = match &adapters.pool {
        Some(pool) => pool.clone(),
        None => connect_lazy(&config.database)?,
    };
    let ports = RequestPasswordResetPorts {
        users: Arc::clone(&adapters.users),
        limiter: limiter(
            adapters.rate_limits.as_ref(),
            &config.rate_limits,
            &adapters.clock,
        )?,
        store: Arc::new(PgPasswordResetStore::new(
            pool,
            mail_outbox(config),
            Arc::clone(&adapters.clock),
        )),
        tokens: Arc::new(RandomTokenGenerator::new()),
        token_hash: Arc::new(Sha256TokenHash::new()),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
        metrics: Arc::clone(metrics),
        audit: Arc::clone(&adapters.audit),
    };
    let settings = RequestPasswordResetSettings {
        frontend_base_url: config.app.frontend_base_url.clone(),
        events_topic: config.kafka.events_topic.clone(),
        token_bytes: usize::try_from(config.tokens.password_reset_token_length)
            .unwrap_or(DEFAULT_TOKEN_BYTES),
        token_lifetime: config.tokens.password_reset_token_lifetime,
        max_pending_stores: MAX_PENDING_STORES,
    };
    Ok(RequestPasswordResetHandler::new(ports, settings))
}

/// The handler of the confirmation of a password reset.
///
/// The confirmer works over the pool of the adapters; without a pool it works over one that
/// connects on first use, so that the handler is built for a test that never reaches it. The
/// registry of the credential-reset hooks holds the hook that removes the passkeys of the user;
/// a story that keeps other credentials registers its hook here. The OAuth hook revokes the tokens of the user in the same transaction.
///
/// # Errors
///
/// [`BootstrapError::Database`] when the database settings are unusable.
pub(super) fn confirm_handler(
    adapters: &Adapters,
    config: &Config,
) -> Result<ConfirmPasswordResetHandler, BootstrapError> {
    let pool = match &adapters.pool {
        Some(pool) => pool.clone(),
        None => connect_lazy(&config.database)?,
    };
    Ok(ConfirmPasswordResetHandler::new(
        ConfirmPasswordResetPorts {
            users: Arc::clone(&adapters.users),
            confirmer: Arc::new(PgPasswordResetConfirmer::new(
                pool,
                mail_outbox(config),
                adapters.user_cache.clone(),
            )),
            hooks: CredentialResetHooks::new()
                .with(Arc::new(PasskeyCredentialsReset))
                .with(Arc::new(OAuthCredentialsReset))
                .with(Arc::new(SocialIdentitiesReset::new(
                    config.kafka.events_topic.clone(),
                    Arc::clone(&adapters.clock),
                    Arc::clone(&adapters.uuid_generator),
                ))),
            hasher: Arc::clone(&adapters.hasher),
            token_hash: Arc::new(Sha256TokenHash::new()),
            lockout: Arc::clone(&adapters.sign_in.lockout),
            clock: Arc::clone(&adapters.clock),
            ids: Arc::clone(&adapters.uuid_generator),
            audit: Arc::clone(&adapters.audit),
            events_topic: config.kafka.events_topic.clone(),
        },
    ))
}

#[cfg(test)]
mod tests;
