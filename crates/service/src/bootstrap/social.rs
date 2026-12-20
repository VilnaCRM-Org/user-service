//! The wiring of the social sign-in: the providers, the store of the flow state, the links of
//! provider accounts and the handler that signs users in with them.

use std::sync::Arc;

use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::persistence::connect_lazy;
use sqlx::PgPool;
use user_application::command::sign_in::{SessionPorts, SessionSettings};
use user_application::command::social_sign_in::{SocialSignInHandler, SocialSignInPorts};
use user_application::http::sign_in::cookie::AuthCookie;
use user_application::http::social_link::redirect::LinkRedirect;
use user_application::http::social_sign_in::SocialSignInState;
use user_application::http::social_sign_in::cookie::FlowCookie;
use user_domain::social::{
    FlowStateStore, SocialEventSink, SocialFlows, SocialIdentityRepository, SocialProviders,
    SocialUnlinkRepository,
};
use user_infrastructure::persistence::{PgSocialEvents, PgSocialIdentities, PgSocialUnlinks};
use user_infrastructure::social::{
    HttpBudget, KeyValueFlowStateStore, ProviderCredentials, SocialFlowPorts, SocialFlowService,
    SocialSettings,
};

use super::{Adapters, BootstrapError, social_identity};
use crate::config::Config;
use crate::config::social::SocialSettings as SocialConfig;

/// The driven ports of the social sign-in.
#[derive(Debug, Clone)]
pub struct SocialPorts {
    /// The providers that are switched on.
    pub providers: SocialProviders,
    /// Where the states of the flows live.
    pub states: Arc<dyn FlowStateStore>,
    /// The linked provider accounts.
    pub identities: Arc<dyn SocialIdentityRepository>,
    /// The records of unlinks.
    pub unlinks: Arc<dyn SocialUnlinkRepository>,
    /// Where the events of a link and of an unlink are stored.
    pub events: Arc<dyn SocialEventSink>,
}

impl SocialPorts {
    /// The ports over `pool`, with the states in `store` and the providers of the configuration.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Social`] when a provider cannot be set up.
    pub fn new(
        pool: PgPool,
        store: Arc<dyn KeyValueStore>,
        config: &Config,
    ) -> Result<Self, BootstrapError> {
        Ok(Self {
            providers: settings(&config.social).providers()?,
            states: Arc::new(KeyValueFlowStateStore::new(store)),
            identities: Arc::new(PgSocialIdentities::new(pool.clone())),
            unlinks: Arc::new(PgSocialUnlinks::new(pool.clone())),
            events: Arc::new(PgSocialEvents::new(pool)),
        })
    }

    /// The ports over a pool that connects on first use, for a test that never signs in.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Database`] when the database settings are unusable,
    /// [`BootstrapError::Social`] when a provider cannot be set up.
    pub fn unconnected(
        config: &Config,
        store: Arc<dyn KeyValueStore>,
    ) -> Result<Self, BootstrapError> {
        Self::new(connect_lazy(&config.database)?, store, config)
    }

    /// The same ports with the states in `store`, which a test replaces by a store of its clock.
    #[must_use]
    pub fn with_state_store(mut self, store: Arc<dyn KeyValueStore>) -> Self {
        self.states = Arc::new(KeyValueFlowStateStore::new(store));
        self
    }

    /// The same ports with `providers`, which a test replaces by providers that need no network.
    #[must_use]
    pub fn with_providers(mut self, providers: SocialProviders) -> Self {
        self.providers = providers;
        self
    }
}

fn credentials(id: &str, secret: &str, redirect_uri: &str) -> ProviderCredentials {
    ProviderCredentials {
        client_id: id.to_owned(),
        client_secret: secret.to_owned(),
        redirect_uri: redirect_uri.to_owned(),
    }
}

/// The settings of the providers as the adapters read them.
fn settings(config: &SocialConfig) -> SocialSettings {
    SocialSettings {
        github: credentials(
            &config.github_client_id,
            config.github_client_secret.expose(),
            &config.github_redirect_uri,
        ),
        google: credentials(
            &config.google_client_id,
            config.google_client_secret.expose(),
            &config.google_redirect_uri,
        ),
        facebook: credentials(
            &config.facebook_client_id,
            config.facebook_client_secret.expose(),
            &config.facebook_redirect_uri,
        ),
        twitter: credentials(
            &config.twitter_client_id,
            config.twitter_client_secret.expose(),
            &config.twitter_redirect_uri,
        ),
        facebook_graph_api_version: config.facebook_graph_api_version.clone(),
        budget: HttpBudget {
            connect_timeout: config.provider_connect_timeout,
            timeout: config.provider_timeout,
            max_retries: config.provider_max_retries,
            ..HttpBudget::default()
        },
        provider_base_url: config.provider_base_url.clone(),
    }
}

/// The start and the consumption of the flows, over the store of the states.
fn flows(adapters: &Adapters, config: &Config) -> Arc<dyn SocialFlows> {
    let ports = &adapters.sign_in;
    Arc::new(SocialFlowService::new(
        SocialFlowPorts {
            providers: adapters.social.providers.clone(),
            store: Arc::clone(&adapters.social.states),
            tokens: Arc::clone(&ports.tokens),
            hash: Arc::clone(&ports.token_hashes),
            clock: Arc::clone(&adapters.clock),
        },
        config.tokens.social_state_ttl,
    ))
}

/// What the sign-in with a social account reads and writes.
fn sign_in_ports(adapters: &Adapters, flows: Arc<dyn SocialFlows>) -> SocialSignInPorts {
    let ports = &adapters.sign_in;
    SocialSignInPorts {
        flows,
        providers: adapters.social.providers.clone(),
        identities: Arc::clone(&adapters.social.identities),
        unlinks: Arc::clone(&adapters.social.unlinks),
        users: Arc::clone(&adapters.users),
        hasher: Arc::clone(&ports.passwords),
        tokens: Arc::clone(&ports.tokens),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
        lockout: Arc::clone(&ports.lockout),
    }
}

/// The ports and the lifetimes of the sessions that a social sign-in opens.
fn sessions(adapters: &Adapters, config: &Config) -> (SessionPorts, SessionSettings) {
    let ports = &adapters.sign_in;
    (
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
    )
}

/// The state of the social routes: the handler over the ports of the sign-in and of the social
/// accounts, the two cookies and the page that a link flow ends on.
#[must_use]
pub(super) fn state(adapters: &Adapters, config: &Config) -> SocialSignInState {
    let flows = flows(adapters, config);
    let link = Arc::new(social_identity::link_handler(adapters, config, &flows));
    let (session_ports, settings) = sessions(adapters, config);
    let handler = SocialSignInHandler::new(
        sign_in_ports(adapters, flows),
        session_ports,
        settings,
        Arc::clone(&adapters.audit),
        link,
    );
    SocialSignInState {
        handler: Arc::new(handler),
        cookie: AuthCookie {
            standard_max_age: config.auth.standard_cookie_max_age,
            remember_me_max_age: config.auth.remember_me_cookie_max_age,
        },
        flow_cookie: FlowCookie {
            max_age: config.tokens.social_state_ttl,
        },
        clock: Arc::clone(&adapters.clock),
        link_redirect: LinkRedirect::new(
            &config.app.frontend_base_url,
            &config.social.link_redirect_path,
        ),
    }
}

#[cfg(test)]
mod tests;
