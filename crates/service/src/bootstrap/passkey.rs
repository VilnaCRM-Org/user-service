//! The wiring of the passkeys: the relying party, the verifier, the challenge store and the
//! passkey sign-up.

use std::sync::Arc;

use shared_domain::Metrics;
use shared_infrastructure::persistence::connect_lazy;
use user_application::command::passkey_sign_in::{PasskeySignInHandler, PasskeySignInPorts};
use user_application::command::passkey_sign_up::{
    PasskeySignUpHandler, PasskeySignUpPorts, PasskeySignUpSettings,
};
use user_application::command::sign_in::{SessionPorts, SessionSettings};
use user_application::http::passkey_sign_in::PasskeySignInState;
use user_application::http::passkey_sign_up::PasskeySignUpState;
use user_application::http::sign_in::cookie::AuthCookie;
use user_domain::passkey::PasskeyCredentialStore;
use user_infrastructure::crypto::{RandomTokenGenerator, Sha256TokenHash};
use user_infrastructure::persistence::{
    PgPasskeyChallenges, PgPasskeyCredentials, PgPasskeySignUpStore,
};
use user_infrastructure::webauthn::{
    ConfigurationError, PasskeyConfiguration, PasskeySettings, WebauthnPasskeys,
};

use super::{Adapters, BootstrapError, mail_outbox};
use crate::config::{AppEnv, Config};

/// The relying party of the configuration, validated.
///
/// The production rules of the PHP `PasskeyConfigurationFactory` (HTTPS origins of the relying
/// party, a relying party id that is not a public suffix) apply in `APP_ENV=prod` once passkey
/// traffic is switched on. While the production gate is closed no ceremony reaches the verifier,
/// so a production service that keeps the development defaults still starts; opening the gate
/// with such settings is refused at startup.
///
/// # Errors
///
/// [`ConfigurationError`] with the message of the first setting that is wrong.
pub(super) fn configuration(config: &Config) -> Result<PasskeyConfiguration, ConfigurationError> {
    let passkey = &config.passkey;
    let gate_open = passkey.production_traffic_enabled && passkey.production_monitoring_ready;
    PasskeyConfiguration::create(&PasskeySettings {
        rp_id: &passkey.rp_id,
        rp_name: &passkey.rp_name,
        allowed_origins: &passkey.allowed_origins,
        timeout: passkey.timeout,
        challenge_ttl: passkey.challenge_ttl,
        production: config.app_env == AppEnv::Prod && gate_open,
    })
}

const fn session_settings(config: &Config) -> SessionSettings {
    SessionSettings {
        standard_session_ttl: config.auth.standard_session_ttl,
        remember_me_session_ttl: config.auth.remember_me_session_ttl,
        refresh_token_lifetime: config.tokens.refresh_token_ttl,
        pending_two_factor_ttl: config.tokens.pending_two_factor_ttl,
    }
}

/// The state of the passkey sign-up routes.
///
/// The stores work over the pool of the adapters; without a pool they work over one that connects
/// on first use, so that the handler is built for a test that never reaches it.
///
/// # Errors
///
/// [`BootstrapError::Database`] when the database settings are unusable and
/// [`BootstrapError::Passkey`] when the relying party is misconfigured.
pub(super) fn sign_up_state(
    adapters: &Adapters,
    metrics: &Arc<dyn Metrics>,
    config: &Config,
) -> Result<PasskeySignUpState, BootstrapError> {
    let pool = match &adapters.pool {
        Some(pool) => pool.clone(),
        None => connect_lazy(&config.database)?,
    };
    let verifier = WebauthnPasskeys::new(&configuration(config)?);
    let sessions = &adapters.sign_in;
    let handler = PasskeySignUpHandler::new(
        PasskeySignUpPorts {
            users: Arc::clone(&adapters.users),
            challenges: Arc::new(PgPasskeyChallenges::new(pool.clone())),
            verifier: Arc::new(verifier),
            store: Arc::new(PgPasskeySignUpStore::new(
                pool,
                adapters.user_cache.clone(),
                mail_outbox(config),
                Arc::clone(&adapters.clock),
            )),
            hasher: Arc::clone(&sessions.passwords),
            tokens: Arc::new(RandomTokenGenerator::new()),
            token_hash: Arc::new(Sha256TokenHash::new()),
            clock: Arc::clone(&adapters.clock),
            ids: Arc::clone(&adapters.uuid_generator),
            metrics: Arc::clone(metrics),
        },
        SessionPorts {
            sessions: Arc::clone(&sessions.sessions),
            access_tokens: Arc::clone(&adapters.access_tokens),
            tokens: Arc::clone(&sessions.tokens),
            hashes: Arc::clone(&sessions.token_hashes),
            clock: Arc::clone(&adapters.clock),
            ids: Arc::clone(&adapters.uuid_generator),
        },
        session_settings(config),
        PasskeySignUpSettings {
            frontend_base_url: config.app.frontend_base_url.clone(),
            events_topic: config.kafka.events_topic.clone(),
        },
        Arc::clone(&adapters.audit),
    );
    Ok(PasskeySignUpState {
        handler: Arc::new(handler),
        clock: Arc::clone(&adapters.clock),
        cookie: AuthCookie {
            standard_max_age: config.auth.standard_cookie_max_age,
            remember_me_max_age: config.auth.remember_me_cookie_max_age,
        },
    })
}

pub(super) mod management;
pub(super) mod registration;

/// The store of the registered passkeys, over the pool of the adapters.
///
/// # Errors
///
/// [`BootstrapError::Database`] when the database settings are unusable.
pub(super) fn credentials(
    adapters: &Adapters,
    config: &Config,
) -> Result<Arc<dyn PasskeyCredentialStore>, BootstrapError> {
    let pool = match &adapters.pool {
        Some(pool) => pool.clone(),
        None => connect_lazy(&config.database)?,
    };
    Ok(Arc::new(PgPasskeyCredentials::new(pool)))
}
/// The state of the passkey sign-in routes.
///
/// The stores work over the pool of the adapters, as those of the sign-up do; the lockout is the
/// one of the password sign-in, which the passkey sign-in reads and never counts.
///
/// # Errors
///
/// [`BootstrapError::Database`] when the database settings are unusable and
/// [`BootstrapError::Passkey`] when the relying party is misconfigured.
pub(super) fn sign_in_state(
    adapters: &Adapters,
    config: &Config,
) -> Result<PasskeySignInState, BootstrapError> {
    let pool = match &adapters.pool {
        Some(pool) => pool.clone(),
        None => connect_lazy(&config.database)?,
    };
    let verifier = WebauthnPasskeys::new(&configuration(config)?);
    let sessions = &adapters.sign_in;
    let handler = PasskeySignInHandler::new(
        PasskeySignInPorts {
            users: Arc::clone(&adapters.users),
            challenges: Arc::new(PgPasskeyChallenges::new(pool.clone())),
            credentials: Arc::new(PgPasskeyCredentials::new(pool)),
            verifier: Arc::new(verifier),
            lockout: Arc::clone(&sessions.lockout),
            clock: Arc::clone(&adapters.clock),
            ids: Arc::clone(&adapters.uuid_generator),
        },
        SessionPorts {
            sessions: Arc::clone(&sessions.sessions),
            access_tokens: Arc::clone(&adapters.access_tokens),
            tokens: Arc::clone(&sessions.tokens),
            hashes: Arc::clone(&sessions.token_hashes),
            clock: Arc::clone(&adapters.clock),
            ids: Arc::clone(&adapters.uuid_generator),
        },
        session_settings(config),
        Arc::clone(&adapters.audit),
    );
    Ok(PasskeySignInState {
        handler: Arc::new(handler),
        clock: Arc::clone(&adapters.clock),
        cookie: AuthCookie {
            standard_max_age: config.auth.standard_cookie_max_age,
            remember_me_max_age: config.auth.remember_me_cookie_max_age,
        },
    })
}

#[cfg(test)]
mod tests;
