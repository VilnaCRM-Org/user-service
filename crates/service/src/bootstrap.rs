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
use health_check_infrastructure::{KeyMaterialProbe, PostgresProbe, ValkeyProbe};
use oauth_application::authorize_endpoint::consent::AuthorizationConsent;
use shared_application::graphql::MutationLimit;
use shared_application::rate_limit::{MissingLimit, PendingSessions};
use shared_domain::port::kv::KeyValueStore;
use shared_domain::port::rate_limit::TokenBucketStore;
use shared_domain::port::storage::StorageError;
use shared_domain::{
    AuditLog, Clock, CommandBus, EventBus, Metrics, QueryBus, Translator, UuidGenerator,
};
use shared_infrastructure::bus::{
    DuplicateHandler, InMemoryCommandBus, InMemoryEventBus, InMemoryQueryBus,
};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::i18n::{CatalogueLoadError, CatalogueTranslator};
use shared_infrastructure::id::UuidV7Generator;
use shared_infrastructure::mail::{MailOutbox, PayloadCipher};
use shared_infrastructure::persistence::connect_lazy;
use shared_infrastructure::telemetry::{PrometheusMetrics, TracingAuditLog};
use shared_infrastructure::valkey::{
    InvalidValkeyUrl, ValkeySettings, ValkeyStore, declare_metrics,
};
use sqlx::PgPool;

use user_application::command::confirm_password_reset::{
    ConfirmPasswordReset, ConfirmPasswordResetHandler,
};
use user_application::command::confirm_user::{
    ConfirmUser, ConfirmUserHandler, ConfirmUserPorts, ConfirmationTarget,
    ConfirmationTargetHandler, TokenLookup,
};
use user_application::command::create_user::{
    CreateUser, CreateUserHandler, CreateUserPorts, CreateUserSettings,
};
use user_application::command::create_user_batch::{CreateUserBatch, CreateUserBatchHandler};
use user_application::command::delete_user::{DeleteUser, DeleteUserHandler, DeleteUserPorts};
use user_application::command::remove_avatar::{
    RemoveAvatar, RemoveAvatarHandler, RemoveAvatarPorts,
};
use user_application::command::request_password_reset::{
    PendingStores, RequestPasswordReset, RequestPasswordResetHandler,
};
use user_application::command::resend_confirmation::{
    ResendConfirmation, ResendConfirmationHandler, ResendConfirmationPorts,
};
use user_application::command::upload_avatar::{
    UploadAvatar, UploadAvatarHandler, UploadAvatarPorts,
};
use user_application::deletion::UserDeletionCleanups;
use user_application::http::create_user_batch::BatchState;
use user_application::query::email_taken::{EmailTaken, EmailTakenHandler};
use user_application::query::get_user::{AvatarUrls, GetUser, GetUserHandler, UserReader};
use user_application::query::list_users::{ListUsers, ListUsersHandler};
use user_application::query::me_user::{MeUser, MeUserHandler};
use user_application::query::serve_avatar::{ServeAvatar, ServeAvatarHandler};
use user_application::session_guard::SessionGuard;
use user_domain::access_token::{AccessTokenIssuer, AccessTokenVerifier};
use user_domain::confirmation::{ConfirmationStore, RegistrationStore};
use user_domain::credential::{CipherError, PasswordHasher};
use user_domain::deletion::AccountRemover;
use user_domain::social::SocialProviders;
use user_domain::user::UserRepository;
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::crypto::{Argon2PasswordHasher, RandomTokenGenerator, Sha256TokenHash};
use user_infrastructure::persistence::confirmation_tokens::PgRegistrationStore;
use user_infrastructure::persistence::confirmations::PgConfirmationStore;
use user_infrastructure::persistence::users::PgUserRepository;
use user_infrastructure::persistence::{
    EmailChangeRequestsCleanup, PasskeyCredentialsCleanup, PasswordResetTokensCleanup,
    PgAccountRemover, SignupMailLimits, SignupMailQuota, SocialIdentityCleanup,
};
use user_infrastructure::social::InvalidProviderSettings;

use crate::config::{AppEnv, Config};
use crate::graphql::schema::{self, ApiSchema};
use crate::http::AppState;
use crate::http::rate_limit::{RateLimitState, gate};
use crate::http::router::assemble;
use crate::oauth_deletion::OAuthCredentialsCleanup;
use sign_in::{SignInPorts, StoredPendingSessions};
use social::SocialPorts;
use two_factor::TwoFactorPorts;

mod access_tokens;
pub mod avatars;
pub mod complete_two_factor;
mod email_change_limiter;
mod oauth;
mod passkey;
mod password_reset;
pub mod profile;
pub mod refresh_token;
pub mod sign_in;
mod sign_out;
pub mod social;
mod social_identity;
pub mod two_factor;

pub use avatars::AvatarPorts;

/// Every driven port of the application.
#[derive(Debug)]
pub struct Adapters {
    /// Health probes in the order database, cache, key material. The message broker is not one of
    /// them: a request only writes its events to the outbox, so an outage of the broker must not
    /// take the API out of rotation.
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
    /// The users, read from the database and written with the cached keys forgotten.
    pub users: Arc<dyn UserRepository>,
    /// The one connection pool of the process. Every repository, store and probe that reads the
    /// database is built over a clone of it, so the process opens at most
    /// `DATABASE_MAX_CONNECTIONS` connections; nothing else in the web process builds a pool.
    pub pool: PgPool,
    /// Stores a registration: the account, its confirmation token, its event and its mail.
    pub registrations: Arc<dyn RegistrationStore>,
    /// Reads, consumes and replaces the confirmation tokens.
    pub confirmations: Arc<dyn ConfirmationStore>,
    /// Hashes the passwords of new accounts.
    pub hasher: Arc<dyn PasswordHasher>,
    /// The ports of the sign-in.
    pub sign_in: SignInPorts,
    /// Removes an account with its sessions, rows and outbox event in one transaction.
    pub account_remover: Arc<dyn AccountRemover>,
    /// The ports of the two-factor use cases.
    pub two_factor: TwoFactorPorts,
    /// The object store and the image pipeline of the avatars.
    pub avatars: AvatarPorts,
    /// The users with their read cache, for the writes that forget the cached keys themselves.
    pub user_cache: CachedUserRepository,
    /// The ports of the social sign-in.
    pub social: SocialPorts,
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
    /// The certificate authority of Valkey cannot be read: the variable and why.
    #[error("invalid Valkey setting {variable}: {reason}")]
    ValkeyAuthority {
        /// The variable of the setting.
        variable: &'static str,
        /// What is wrong with it; never holds a value.
        reason: String,
    },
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
    /// The key of the two-factor secrets is not a base64 key of 32 bytes.
    #[error("TWO_FACTOR_ENCRYPTION_KEY is not a base64 key of 32 bytes")]
    TwoFactorKey(#[source] CipherError),
    /// The avatar store cannot be built: its bucket settings or its directory are unusable.
    #[error(transparent)]
    Storage(#[from] StorageError),
    /// A social provider cannot be set up.
    #[error(transparent)]
    Social(#[from] InvalidProviderSettings),
    /// The passkey relying party is misconfigured.
    #[error(transparent)]
    Passkey(#[from] user_infrastructure::webauthn::ConfigurationError),
}

/// The `Retry-After` hint of an unavailable Valkey.
const VALKEY_RETRY_AFTER: Duration = Duration::from_secs(1);

/// The hasher of every password of the service, with the Argon2id parameters of the environment.
#[must_use]
pub fn password_hasher(config: &Config) -> Arc<dyn PasswordHasher> {
    Arc::new(argon2_hasher(config))
}

/// The Argon2id hasher with the parameters of the environment.
#[must_use]
pub fn argon2_hasher(config: &Config) -> Argon2PasswordHasher {
    let hasher = Argon2PasswordHasher::with_params(
        config.auth.password_hash_memory_kib,
        config.auth.password_hash_iterations,
        config.auth.password_hash_parallelism,
    );
    match usize::try_from(config.auth.password_hash_max_waiters) {
        Ok(waiters) if waiters > 0 => hasher.with_max_waiters(waiters),
        _ => hasher,
    }
}

/// The Valkey client of `url` with the timeouts of the configuration, which records its calls in
/// `metrics`.
fn valkey_store(
    config: &Config,
    url: String,
    metrics: &Arc<PrometheusMetrics>,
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
    .with_metrics(Arc::<PrometheusMetrics>::clone(metrics)))
}

/// The Valkey client of the lockout counters.
fn lockout_store(
    config: &Config,
    metrics: &Arc<PrometheusMetrics>,
) -> Result<Arc<dyn KeyValueStore>, BootstrapError> {
    let url = config.valkey.lockout_url().to_owned();
    Ok(Arc::new(valkey_store(config, url, metrics)?))
}

impl Adapters {
    /// The production wiring: the one lazy connection pool of the process, Valkey clients that
    /// connect on their first use, the key files and the in-process event bus.
    ///
    /// Nothing here touches the network; the first connection is made by the first request or
    /// probe that needs it.
    ///
    /// # Errors
    ///
    /// Returns [`BootstrapError::Database`], [`BootstrapError::Valkey`],
    /// [`BootstrapError::Kafka`] or [`BootstrapError::Storage`] when the URL or the settings of the
    /// dependency are unusable.
    pub fn connect(config: &Config) -> Result<Self, BootstrapError> {
        let pool = connect_lazy(&config.database)?;
        let metrics = Arc::new(PrometheusMetrics::new());
        declare_metrics(&metrics);
        let valkey = Arc::new(valkey_store(config, config.valkey.url.clone(), &metrics)?);
        let users = CachedUserRepository::new(
            Arc::new(PgUserRepository::new(pool.clone())),
            Arc::<ValkeyStore>::clone(&valkey),
        );
        let account_remover = PgAccountRemover::new(pool.clone(), users.clone());
        let kv = Arc::<ValkeyStore>::clone(&valkey);
        let lockout_store = lockout_store(config, &metrics)?;
        let sign_in = SignInPorts::new(pool.clone(), Arc::clone(&lockout_store), config);
        let two_factor = TwoFactorPorts::new(pool.clone(), users.clone(), lockout_store, config)?;
        let social = SocialPorts::new(pool.clone(), Arc::<ValkeyStore>::clone(&valkey), config)?;
        let buckets: Arc<dyn TokenBucketStore> = valkey;
        // The web process contacts no broker; settings that cannot describe one still stop it.
        config
            .kafka
            .client()
            .map_err(|(variable, reason)| BootstrapError::Kafka { variable, reason })?;
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let uuid_generator: Arc<dyn UuidGenerator> = Arc::new(UuidV7Generator);
        let (access_tokens, verifier) =
            access_tokens::access_tokens(config, &clock, &uuid_generator);
        let (registrations, confirmations) = stores(config, &pool, &users, &clock);
        Ok(Self {
            probes: probes(config, &pool, kv),
            event_bus: event_bus(),
            clock,
            uuid_generator,
            metrics,
            audit: Arc::new(TracingAuditLog::new(config.app.secret.expose())),
            access_tokens,
            verifier,
            rate_limits: Some(buckets),
            users: Arc::new(users.clone()),
            pool,
            registrations,
            confirmations,
            hasher: password_hasher(config),
            sign_in,
            account_remover: Arc::new(account_remover),
            two_factor,
            avatars: AvatarPorts::connect(config)?,
            user_cache: users,
            social,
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
        self.two_factor = self
            .two_factor
            .with_lockout_store(Arc::clone(&store), config);
        self.sign_in = self.sign_in.with_lockout_store(store, config);
        self
    }

    /// Keeps the states of the social flows in `store`, which a test replaces by a store of its
    /// clock, and answers for the providers with `providers`, which need no network.
    #[must_use]
    pub fn with_social(
        mut self,
        store: Arc<dyn KeyValueStore>,
        providers: SocialProviders,
    ) -> Self {
        self.social = self
            .social
            .with_state_store(store)
            .with_providers(providers);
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

/// The health probes in the order database, cache, key material.
fn probes(
    config: &Config,
    pool: &PgPool,
    cache: Arc<dyn KeyValueStore>,
) -> Vec<Arc<dyn HealthProbe>> {
    vec![
        Arc::new(PostgresProbe::new(pool.clone())),
        Arc::new(ValkeyProbe::new(cache)),
        Arc::new(KeyMaterialProbe::new(key_files(config))),
    ]
}

/// The outbox of the mail intents: the payloads are sealed with the key of the mail group and the
/// `Message-ID` carries the domain of the sender.
fn mail_outbox(config: &Config) -> MailOutbox {
    let sender = config.mail.sender.as_str();
    let domain = sender.rsplit_once('@').map_or(sender, |(_, domain)| domain);
    MailOutbox::new(
        Arc::new(PayloadCipher::new(
            config.mail.payload_encryption_key.expose(),
        )),
        domain.trim_end_matches('>'),
    )
}

/// The daily limit of the sign-up mails, which every store that orders one shares.
fn signup_mail_quota(config: &Config) -> SignupMailQuota {
    SignupMailQuota::new(
        SignupMailLimits {
            everyone: config.limits.signup_mail_daily_limit,
            recipient: config.limits.signup_mail_recipient_daily_limit,
        },
        config.mail.payload_encryption_key.expose(),
    )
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
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a command has two handlers.
fn register_commands(
    bus: InMemoryCommandBus,
    create_user: CreateUserHandler,
    create_user_batch: CreateUserBatchHandler,
    delete_user: DeleteUserHandler,
    password_reset: (RequestPasswordResetHandler, ConfirmPasswordResetHandler),
) -> Result<InMemoryCommandBus, BootstrapError> {
    let (request_password_reset, confirm_password_reset) = password_reset;
    Ok(bus
        .register::<CreateUser, _>(create_user)?
        .register::<CreateUserBatch, _>(create_user_batch)?
        .register::<DeleteUser, _>(delete_user)?
        .register::<RequestPasswordReset, _>(request_password_reset)?
        .register::<ConfirmPasswordReset, _>(confirm_password_reset)?)
}

/// The permits of the avatar decodes: one per unit of parallelism of the machine, so that the
/// decodes that run at once never exceed the cores that can run them, and the uploads over that
/// wait for a permit.
fn decode_permits() -> Arc<tokio::sync::Semaphore> {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    Arc::new(tokio::sync::Semaphore::new(cores))
}

/// Registers the handlers of the avatar uploads and removals.
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a command has two handlers.
fn register_avatar_commands(
    bus: InMemoryCommandBus,
    adapters: &Adapters,
) -> Result<InMemoryCommandBus, BootstrapError> {
    let upload = UploadAvatarHandler::new(UploadAvatarPorts {
        audit: Arc::clone(&adapters.audit),
        users: Arc::clone(&adapters.users),
        session: SessionGuard::new(
            Arc::clone(&adapters.sign_in.sessions),
            Arc::clone(&adapters.clock),
        ),
        processor: Arc::clone(&adapters.avatars.processor),
        store: Arc::clone(&adapters.avatars.store),
        ids: Arc::clone(&adapters.uuid_generator),
        decodes: decode_permits(),
    });
    let remove = RemoveAvatarHandler::new(RemoveAvatarPorts {
        audit: Arc::clone(&adapters.audit),
        users: Arc::clone(&adapters.users),
        session: SessionGuard::new(
            Arc::clone(&adapters.sign_in.sessions),
            Arc::clone(&adapters.clock),
        ),
        store: Arc::clone(&adapters.avatars.store),
    });
    Ok(bus
        .register::<UploadAvatar, _>(upload)?
        .register::<RemoveAvatar, _>(remove)?)
}

/// The handler of the registration of an account.
fn create_user_handler(
    adapters: &Adapters,
    metrics: &Arc<dyn Metrics>,
    config: &Config,
) -> CreateUserHandler {
    let ports = CreateUserPorts {
        users: Arc::clone(&adapters.users),
        registrations: Arc::clone(&adapters.registrations),
        hasher: Arc::clone(&adapters.hasher),
        tokens: Arc::new(RandomTokenGenerator::new()),
        token_hash: Arc::new(Sha256TokenHash::new()),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
        metrics: Arc::clone(metrics),
    };
    let settings = CreateUserSettings {
        frontend_base_url: config.app.frontend_base_url.clone(),
        events_topic: config.kafka.events_topic.clone(),
        privacy_versions: config.app.privacy_policy_versions.clone(),
    };
    CreateUserHandler::new(ports, settings)
}

/// The handler of the registration of a batch of accounts, built on the handler of one.
fn create_user_batch_handler(
    adapters: &Adapters,
    metrics: &Arc<dyn Metrics>,
    config: &Config,
) -> CreateUserBatchHandler {
    CreateUserBatchHandler::new(
        create_user_handler(adapters, metrics, config),
        avatar_urls(config),
    )
}

/// The cleanups that run when an account is removed, whoever removes it.
///
/// The deletion by its owner and the reaper of unconfirmed accounts share them. A story that keeps
/// rows of a user registers its
/// [`user_application::deletion::UserDeletionCleanup`] here.
#[must_use]
pub fn deletion_cleanups() -> UserDeletionCleanups {
    UserDeletionCleanups::new()
        .with(Arc::new(PasswordResetTokensCleanup))
        .with(Arc::new(EmailChangeRequestsCleanup))
        .with(Arc::new(SocialIdentityCleanup))
        .with(Arc::new(OAuthCredentialsCleanup))
        .with(Arc::new(PasskeyCredentialsCleanup))
}

/// The handler of the deletion of an account.
fn delete_user_handler(adapters: &Adapters, config: &Config) -> DeleteUserHandler {
    DeleteUserHandler::new(DeleteUserPorts {
        audit: Arc::clone(&adapters.audit),
        users: Arc::clone(&adapters.users),
        remover: Arc::clone(&adapters.account_remover),
        step_up: profile::step_up(adapters),
        cleanups: deletion_cleanups(),
        store: Arc::clone(&adapters.avatars.store),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
        events_topic: config.kafka.events_topic.clone(),
    })
}

/// Registers the query handlers of every area; a feature story adds one line here.
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a query has two handlers.
fn register_queries(
    bus: InMemoryQueryBus,
    users: &UserReader,
    repository: &Arc<dyn UserRepository>,
) -> Result<InMemoryQueryBus, BootstrapError> {
    Ok(bus
        .register::<GetUser, _>(GetUserHandler::new(users.clone()))?
        .register::<ListUsers, _>(ListUsersHandler::new(users.clone()))?
        .register::<MeUser, _>(MeUserHandler::new(users.clone()))?
        .register::<EmailTaken, _>(EmailTakenHandler::new(Arc::clone(repository)))?)
}

/// The users as the reads of the profile and of the session gate see them: answered from the cache,
/// which holds no credential. Every path that judges or changes a credential uses
/// [`Adapters::users`], which always reads the database.
pub(crate) fn cached_reads(adapters: &Adapters) -> Arc<dyn UserRepository> {
    Arc::new(adapters.user_cache.reading(Arc::clone(&adapters.users)))
}

/// The lookup of a confirmation token over the adapters.
fn token_lookup(adapters: &Adapters) -> TokenLookup {
    TokenLookup::new(
        Arc::clone(&adapters.users),
        Arc::clone(&adapters.confirmations),
        Arc::new(Sha256TokenHash::new()),
        Arc::clone(&adapters.clock),
    )
}

/// Registers the handlers of the e-mail confirmation and of its resend (story 6.2).
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a command has two handlers.
fn register_confirmation_commands(
    bus: InMemoryCommandBus,
    adapters: &Adapters,
    config: &Config,
) -> Result<InMemoryCommandBus, BootstrapError> {
    let confirm = ConfirmUserPorts {
        confirmations: Arc::clone(&adapters.confirmations),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
    };
    let resend = ResendConfirmationPorts {
        users: Arc::clone(&adapters.users),
        confirmations: Arc::clone(&adapters.confirmations),
        tokens: Arc::new(RandomTokenGenerator::new()),
        token_hash: Arc::new(Sha256TokenHash::new()),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
    };
    Ok(bus
        .register::<ConfirmUser, _>(ConfirmUserHandler::new(
            confirm,
            config.kafka.events_topic.clone(),
        ))?
        .register::<ResendConfirmation, _>(ResendConfirmationHandler::new(
            resend,
            config.app.frontend_base_url.clone(),
        ))?)
}

/// Registers the query that finds the account of a confirmation token (story 6.2).
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a query has two handlers.
fn register_confirmation_queries(
    bus: InMemoryQueryBus,
    adapters: &Adapters,
    config: &Config,
) -> Result<InMemoryQueryBus, BootstrapError> {
    Ok(
        bus.register::<ConfirmationTarget, _>(ConfirmationTargetHandler::new(
            token_lookup(adapters),
            AvatarUrls::new(&config.avatars.public_base_url, avatar_prefix(config)),
        ))?,
    )
}

/// Where the avatars are served from: the public origin, and for the S3 driver the key prefix of
/// the bucket, which is part of the URL path.
fn avatar_urls(config: &Config) -> AvatarUrls {
    AvatarUrls::new(&config.avatars.public_base_url, avatar_prefix(config))
}

/// The stores that write a user together with its tokens and mails in one transaction.
fn stores(
    config: &Config,
    pool: &PgPool,
    users: &CachedUserRepository,
    clock: &Arc<dyn Clock>,
) -> (Arc<dyn RegistrationStore>, Arc<dyn ConfirmationStore>) {
    let registrations = PgRegistrationStore::new(
        pool.clone(),
        users.clone(),
        mail_outbox(config),
        Arc::clone(clock),
        signup_mail_quota(config),
    );
    let confirmations = PgConfirmationStore::new(
        pool.clone(),
        users.clone(),
        mail_outbox(config),
        Arc::clone(clock),
        signup_mail_quota(config),
    );
    (Arc::new(registrations), Arc::new(confirmations))
}

/// The key prefix of the avatar bucket that is part of the URL path; empty for the local driver.
fn avatar_prefix(config: &Config) -> &str {
    if config.avatars.storage_driver == "s3" {
        config.avatars.s3_prefix.as_str()
    } else {
        ""
    }
}

/// The rate limiters over the buckets of the adapters, when they have some.
fn rate_limit_state(
    adapters: &Adapters,
    config: &Config,
) -> Result<Option<RateLimitState>, BootstrapError> {
    let pending: Arc<dyn PendingSessions> = Arc::new(StoredPendingSessions::new(
        Arc::clone(&adapters.sign_in.sessions),
        Arc::clone(&adapters.clock),
    ));
    adapters
        .rate_limits
        .as_ref()
        .map(|store| {
            let gate = gate(
                Arc::clone(store),
                Arc::clone(&adapters.clock),
                &config.rate_limits,
                Arc::clone(&adapters.verifier),
                pending,
            )?;
            Ok(RateLimitState {
                gate: Arc::new(gate),
                max_body: config.max_body_bytes,
                metrics: Arc::<PrometheusMetrics>::clone(&adapters.metrics),
            })
        })
        .transpose()
}

/// The two buses of the application and the work its handlers leave running.
type Buses = (Arc<dyn CommandBus>, Arc<dyn QueryBus>, PendingStores);

/// The command and the query bus with every handler of the application registered.
fn buses(
    adapters: &Adapters,
    metrics: &Arc<dyn Metrics>,
    config: &Config,
) -> Result<Buses, BootstrapError> {
    let request_reset = password_reset::handler(adapters, metrics, config)?;
    let pending = request_reset.pending_stores();
    let confirm_reset = password_reset::confirm_handler(adapters, config);
    let registered = register_commands(
        InMemoryCommandBus::new(),
        create_user_handler(adapters, metrics, config),
        create_user_batch_handler(adapters, metrics, config),
        delete_user_handler(adapters, config),
        (request_reset, confirm_reset),
    );
    let commands = register_confirmation_commands(registered?, adapters, config)?;
    let commands = profile::register_commands(commands, adapters, config)?;
    let commands = social_identity::register_commands(commands, adapters, config)?;
    let commands: Arc<dyn CommandBus> = Arc::new(register_avatar_commands(commands, adapters)?);
    let repository = Arc::clone(&adapters.users);
    let reader = UserReader::new(cached_reads(adapters), avatar_urls(config));
    let registered = register_queries(InMemoryQueryBus::new(), &reader, &repository);
    let queries = register_confirmation_queries(registered?, adapters, config)?;
    let queries = profile::register_queries(queries, &repository, adapters)?;
    let queries = social_identity::register_queries(queries, adapters)?;
    let serve = ServeAvatarHandler::new(
        Arc::clone(&adapters.avatars.store),
        adapters.avatars.serves_itself,
    );
    let queries: Arc<dyn QueryBus> = Arc::new(queries.register::<ServeAvatar, _>(serve)?);
    Ok((commands, queries, pending))
}

/// The metrics recorder of the adapters, as the port the handlers know.
fn metrics_port(adapters: &Adapters) -> Arc<dyn Metrics> {
    Arc::<PrometheusMetrics>::clone(&adapters.metrics)
}

/// Registers every handler, builds the command and query buses, the state, the `GraphQL` schema
/// and the router with its middleware.
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a message has two handlers.
pub fn router(adapters: Adapters, config: &Config) -> Result<Router, BootstrapError> {
    let consent = oauth::configured_consent(config.auth.oauth_authorize_implicit_consent);
    router_with_consent(adapters, config, consent)
}

/// [`router`] with the decision of the authorization endpoint in the hands of the caller; the
/// end-to-end tests use it to refuse a request that a signed-in user would grant.
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a message has two handlers.
pub fn router_with_consent(
    adapters: Adapters,
    config: &Config,
    consent: Arc<dyn AuthorizationConsent>,
) -> Result<Router, BootstrapError> {
    wire(adapters, config, consent).map(|(router, _pending)| router)
}

/// [`router`] with the password-reset stores that run after their answer, which a graceful stop
/// drains.
///
/// # Errors
///
/// Returns [`BootstrapError::DuplicateHandler`] when a message has two handlers.
pub fn draining_router(
    adapters: Adapters,
    config: &Config,
) -> Result<(Router, PendingStores), BootstrapError> {
    let consent = oauth::configured_consent(config.auth.oauth_authorize_implicit_consent);
    wire(adapters, config, consent)
}

fn wire(
    adapters: Adapters,
    config: &Config,
    consent: Arc<dyn AuthorizationConsent>,
) -> Result<(Router, PendingStores), BootstrapError> {
    let metrics = metrics_port(&adapters);
    let (commands, queries, pending) = buses(&adapters, &metrics, config)?;
    let sign_in = sign_in::state(&adapters, config);
    let complete_two_factor = complete_two_factor::state(&adapters, config);
    let refresh_token = refresh_token::state(&adapters, config);
    let two_factor = two_factor::state(&adapters, config);
    let (sign_out_state, sign_out_all_state, session_gate) = sign_out::wiring(&adapters, config);
    let social_sign_in = social::state(&adapters, config);
    let passkey_sign_up = passkey::sign_up_state(&adapters, &metrics, config)?;
    let passkey_registration = passkey::registration::state(&adapters, config)?;
    let passkey_management = passkey::management::state(&adapters, config);
    let passkey_sign_in = passkey::sign_in_state(&adapters, config)?;
    let rate_limit = rate_limit_state(&adapters, config)?;
    let oauth = oauth::state_of(&adapters, config, consent);
    let health_check = health_check_state(adapters.probes, config);
    let translator: Arc<dyn Translator> = Arc::new(CatalogueTranslator::embedded()?);
    let schema_ports = (Arc::clone(&adapters.clock), Arc::clone(&adapters.event_bus));
    let user_batch = batch_state(&commands, &queries, &adapters.uuid_generator, config);
    let state = AppState {
        health_check,
        oauth,
        metrics,
        audit: adapters.audit,
        translator,
        verifier: adapters.verifier,
        session_gate,
        rate_limit,
        queries,
        commands,
        uuid_generator: adapters.uuid_generator,
        sign_in,
        complete_two_factor,
        refresh_token,
        two_factor,
        social_sign_in,
        user_batch,
        sign_out: sign_out_state,
        sign_out_all: sign_out_all_state,
        passkey_sign_up,
        passkey_registration,
        passkey_management,
        passkey_sign_in,
    };
    let schema = graphql_schema(&state, schema_ports, config);
    Ok((assemble(&state, schema, config), pending))
}

/// The `GraphQL` schema over the buses, the handlers and the ports of `state`.
fn graphql_schema(
    state: &AppState,
    (clock, event_bus): (Arc<dyn Clock>, Arc<dyn EventBus>),
    config: &Config,
) -> ApiSchema {
    schema::builder_for(config.app_env != AppEnv::Prod)
        .extension(MutationLimit::new(
            usize::try_from(config.limits.graphql_max_root_mutations).unwrap_or(usize::MAX),
        ))
        .data(Arc::clone(&state.translator))
        .data(Arc::clone(&state.commands))
        .data(Arc::clone(&state.queries))
        .data(clock)
        .data(Arc::clone(&state.uuid_generator))
        .data(event_bus)
        .data(Arc::clone(&state.metrics))
        .data(Arc::clone(&state.audit))
        .data(Arc::clone(&state.sign_in.handler))
        .data(Arc::clone(&state.complete_two_factor.handler))
        .data(Arc::clone(&state.refresh_token.handler))
        .data(state.two_factor.clone())
        .data(Arc::clone(&state.passkey_sign_up.handler))
        .data(Arc::clone(&state.passkey_registration.handler))
        .data(Arc::clone(&state.passkey_sign_in.handler))
        .data(Arc::clone(&state.sign_out.handler))
        .data(Arc::clone(&state.sign_out_all.handler))
        .finish()
}

fn batch_state(
    commands: &Arc<dyn CommandBus>,
    queries: &Arc<dyn QueryBus>,
    ids: &Arc<dyn UuidGenerator>,
    config: &Config,
) -> BatchState {
    BatchState {
        queries: Arc::clone(queries),
        commands: Arc::clone(commands),
        ids: Arc::clone(ids),
        max_size: usize::try_from(config.limits.user_batch_max_size).unwrap_or(usize::MAX),
    }
}

fn health_check_state(probes: Vec<Arc<dyn HealthProbe>>, config: &Config) -> HealthCheckState {
    let service = HealthService::new(probes, config.health_probe_timeout);
    HealthCheckState {
        service: Arc::new(service),
    }
}

#[cfg(test)]
mod tests;
