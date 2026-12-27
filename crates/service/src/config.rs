//! Typed configuration of the service, parsed and validated from the command-line arguments.
//!
//! [`Config::from_args`] collects every problem instead of stopping at the first one. A problem
//! names the environment variable and a reason that never contains a value, so a secret that is
//! malformed is not echoed.

use std::fmt::Display;
use std::net::{IpAddr, Ipv4Addr};
use std::ops::RangeInclusive;
use std::str::FromStr;
use std::time::Duration;

use shared_infrastructure::persistence::{
    DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT, DEFAULT_IDLE_TIMEOUT, DEFAULT_LOCK_TIMEOUT,
    DEFAULT_MAX_LIFETIME, DEFAULT_STATEMENT_CACHE_CAPACITY, MAX_STATEMENT_TIMEOUT,
    MIN_STATEMENT_TIMEOUT, PostgresSettings, ensure_direct, is_pooled,
};
use sqlx::postgres::PgConnectOptions;
use tracing_subscriber::EnvFilter;

use crate::cli::{DatabaseArgs, MailRelayArgs, ManagementArgs, MigrateArgs, ServeArgs, WorkerArgs};

pub mod app;
pub mod auth;
pub mod avatars;
pub mod catalogue;
pub mod flags;
pub mod gateway;
pub mod kafka;
pub mod limits;
pub mod mail;
pub mod passkey;
pub mod read;
pub mod rules;
pub mod social;
pub mod tokens;
pub mod valkey;

use app::AppSettings;
use auth::AuthSettings;
use avatars::AvatarsSettings;
use flags::FlagsSettings;
use gateway::GatewaySettings;
use kafka::KafkaSettings;
use limits::{LimitsSettings, RateLimitsSettings};
use mail::MailSettings;
use passkey::PasskeySettings;
use read::{Collector, Parsed};
use shared_infrastructure::kafka::KafkaSettings as KafkaClientSettings;
use social::SocialSettings;
use tokens::TokensSettings;
use valkey::ValkeySettings;

/// Deployment environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEnv {
    /// Local development: the GraphQL explorer is served.
    Dev,
    /// Automated tests.
    Test,
    /// Production.
    Prod,
}

/// One invalid or missing variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigProblem {
    /// Name of the environment variable.
    pub variable: &'static str,
    /// What is wrong with it; never contains the value.
    pub reason: String,
}

/// Every problem of a configuration.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the configuration is invalid ({} problem(s))", .0.len())]
pub struct ConfigErrors(Vec<ConfigProblem>);

impl ConfigErrors {
    /// The problems in the order of the variables of the configuration table; the rules that
    /// relate two variables come last.
    #[must_use]
    pub fn problems(&self) -> &[ConfigProblem] {
        &self.0
    }
}

/// How the service reaches PostgreSQL: through the pooler or directly, and whether the deployment
/// said so (`DATABASE_POOLED`) or the host name and the port were guessed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatabasePooling {
    /// The value of `DATABASE_POOLED`; absent when the guess decides.
    pub declared: Option<bool>,
    /// Whether the connection goes through the pooler, as the service treats it.
    pub effective: bool,
}

impl DatabasePooling {
    fn resolve(url: &str, declared: Option<bool>) -> Self {
        Self {
            declared,
            effective: is_pooled(url, declared) == Ok(true),
        }
    }
}

/// The validated configuration of `serve` and `check-config`.
#[derive(Debug, Clone)]
pub struct Config {
    /// Deployment environment.
    pub app_env: AppEnv,
    /// Address to listen on.
    pub host: IpAddr,
    /// Port to listen on; 0 selects any free port.
    pub port: u16,
    /// Port of the management listener (`/metrics`); 0 selects any free port.
    pub management_port: u16,
    /// `tracing` filter directives.
    pub log_level: String,
    /// PostgreSQL pool settings.
    pub database: PostgresSettings,
    /// Whether the database connection goes through the pooler, and how that was decided.
    pub database_pooling: DatabasePooling,
    /// Timeout of one health probe.
    pub health_probe_timeout: Duration,
    /// Budget of one HTTP request.
    pub request_timeout: Duration,
    /// Time a client gets to send the head of a request before its connection is closed.
    pub header_read_timeout: Duration,
    /// Largest accepted request body in bytes.
    pub max_body_bytes: usize,
    /// Time the in-flight requests get to finish after a termination signal.
    pub shutdown_grace_period: Duration,
    /// Application identity, public URLs and CORS.
    pub app: AppSettings,
    /// Valkey connection and read cache.
    pub valkey: ValkeySettings,
    /// Token issuer, sessions, lockout and keys.
    pub auth: AuthSettings,
    /// Token lifetimes and lengths.
    pub tokens: TokensSettings,
    /// Social sign-in providers.
    pub social: SocialSettings,
    /// Passkey relying party.
    pub passkey: PasskeySettings,
    /// Avatar storage and limits.
    pub avatars: AvatarsSettings,
    /// Mail sender and SMTP relay.
    pub mail: MailSettings,
    /// Kafka and event delivery.
    pub kafka: KafkaSettings,
    /// Feature flags.
    pub flags: FlagsSettings,
    /// Batch limits.
    pub limits: LimitsSettings,
    /// The in-app rate limiters.
    pub rate_limits: RateLimitsSettings,
    /// Gateway trust.
    pub gateway: GatewaySettings,
}

/// The settings of the groups of the catalogue.
struct Groups {
    app: AppSettings,
    valkey: ValkeySettings,
    auth: AuthSettings,
    tokens: TokensSettings,
    social: SocialSettings,
    passkey: PasskeySettings,
    avatars: AvatarsSettings,
    mail: MailSettings,
    kafka: KafkaSettings,
    flags: FlagsSettings,
    limits: LimitsSettings,
    rate_limits: RateLimitsSettings,
    gateway: GatewaySettings,
}

impl Groups {
    fn parse(collector: &mut Collector, args: &ServeArgs) -> Option<Self> {
        let app = AppSettings::parse(collector, &args.app);
        let valkey = ValkeySettings::parse(collector, &args.valkey);
        let auth = AuthSettings::parse(collector, &args.auth);
        let tokens = TokensSettings::parse(collector, &args.tokens);
        let social = SocialSettings::parse(collector, &args.social);
        let passkey = PasskeySettings::parse(collector, &args.passkey);
        let avatars = AvatarsSettings::parse(collector, &args.avatars);
        let mail = MailSettings::parse(collector, &args.mail);
        let kafka = KafkaSettings::parse(collector, &args.kafka);
        let flags = FlagsSettings::parse(collector, &args.flags);
        let limits = LimitsSettings::parse(collector, &args.limits);
        let rate_limits = RateLimitsSettings::parse(collector, &args.rate_limits);
        let gateway = GatewaySettings::parse(collector, &args.gateway);
        let app = app?;
        let social = social?.with_redirect_defaults(&app.api_base_url);
        Some(Self {
            app,
            valkey: valkey?,
            auth: auth?,
            tokens: tokens?,
            social,
            passkey: passkey?,
            avatars: avatars?,
            mail: mail?,
            kafka: kafka?,
            flags: flags?,
            limits: limits?,
            rate_limits: rate_limits?,
            gateway: gateway?,
        })
    }
}

impl Config {
    /// Parses and validates every setting, including the rules between settings.
    ///
    /// # Errors
    ///
    /// Returns every problem found, each naming its environment variable.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the arguments are handed over to the configuration (AD-07)"
    )]
    pub fn from_args(args: ServeArgs) -> Result<Self, ConfigErrors> {
        let mut collector = Collector::default();
        let server = server(&mut collector, &args);
        let database = database(
            &mut collector,
            &args.database,
            server.as_ref().map(|server| server.app_env),
        );
        let http = http_limits(&mut collector, &args);
        let groups = Groups::parse(&mut collector, &args);
        let (Some(server), Some(database), Some(http), Some(groups)) =
            (server, database, http, groups)
        else {
            return Err(ConfigErrors(collector.problems));
        };
        let declared = declared_pooled(args.database.pooled.as_deref())
            .ok()
            .flatten();
        let pooling = DatabasePooling::resolve(&database.url, declared);
        let mut config = Self::assemble(server, (database, pooling), &http, groups);
        rules::check(&mut collector, &mut config);
        if collector.problems.is_empty() {
            Ok(config)
        } else {
            Err(ConfigErrors(collector.problems))
        }
    }

    fn assemble(
        server: Server,
        (database, database_pooling): (PostgresSettings, DatabasePooling),
        http: &HttpLimits,
        groups: Groups,
    ) -> Self {
        Self {
            app_env: server.app_env,
            host: server.host,
            port: server.port,
            management_port: server.management_port,
            log_level: server.log_level,
            database,
            database_pooling,
            health_probe_timeout: http.health_probe_timeout,
            request_timeout: http.request_timeout,
            header_read_timeout: http.header_read_timeout,
            max_body_bytes: http.max_body_bytes,
            shutdown_grace_period: http.shutdown_grace_period,
            app: groups.app,
            valkey: groups.valkey,
            auth: groups.auth,
            tokens: groups.tokens,
            social: groups.social,
            passkey: groups.passkey,
            avatars: groups.avatars,
            mail: groups.mail,
            kafka: groups.kafka,
            flags: groups.flags,
            limits: groups.limits,
            rate_limits: groups.rate_limits,
            gateway: groups.gateway,
        }
    }
}

/// The settings of `migrate` and `migrate revert`: the database and how long to wait for it.
#[derive(Debug, Clone)]
pub struct MigrateSettings {
    /// The PostgreSQL pool.
    pub database: PostgresSettings,
    /// How long to wait for the database, one attempt per second.
    pub wait_timeout: Duration,
}

impl MigrateSettings {
    /// Parses and validates the database variables and `DATABASE_WAIT_TIMEOUT`.
    ///
    /// # Errors
    ///
    /// Returns every problem found, each naming its environment variable.
    pub fn from_args(args: &MigrateArgs) -> Result<Self, ConfigErrors> {
        let mut collector = Collector::default();
        let app_env = collector.collect("APP_ENV", app_env(args.app_env.as_deref()));
        let url_variable = if args.migration_url.is_some() {
            "DATABASE_MIGRATION_URL"
        } else {
            "DATABASE_URL"
        };
        let effective = DatabaseArgs {
            url: args
                .migration_url
                .clone()
                .or_else(|| args.database.url.clone()),
            ..args.database.clone()
        };
        let database = database(&mut collector, &effective, app_env);
        for problem in &mut collector.problems {
            if problem.variable == "DATABASE_URL" {
                problem.variable = url_variable;
            }
        }
        let wait = collector.collect(
            "DATABASE_WAIT_TIMEOUT",
            duration(args.wait_timeout.as_deref(), Duration::from_secs(30)),
        );
        // The migrator holds an advisory lock that a pooler in transaction mode cannot keep, so a
        // host that names the pooler is refused whichever variable supplied it.
        // `database` above has already reported an invalid DATABASE_POOLED.
        let declared = declared_pooled(args.database.pooled.as_deref())
            .ok()
            .flatten();
        let direct = database.as_ref().and_then(|settings| {
            collector.collect(
                url_variable,
                ensure_direct(&settings.url, declared).map_err(|error| error.to_string()),
            )
        });
        // Migrations carry the schema and the owner's credentials: prod refuses a development
        // password and a weak `sslmode` here as it does for the services.
        if let (Some(AppEnv::Prod), Some(settings)) = (app_env, &database) {
            rules::database_password(&mut collector, url_variable, &settings.url);
            rules::database_transport(&mut collector, url_variable, &settings.url);
        }
        match (database, wait, direct) {
            (Some(database), Some(wait_timeout), Some(())) if collector.problems.is_empty() => {
                Ok(Self {
                    database,
                    wait_timeout,
                })
            }
            _ => Err(ConfigErrors(collector.problems)),
        }
    }
}

/// The settings of the worker commands (`outbox-relay`, `replay-outbox`, `consume`, `redrive`): the
/// log filter, the database and Kafka.
#[derive(Debug, Clone)]
pub struct WorkerSettings {
    /// `tracing` filter directives.
    pub log_level: String,
    /// PostgreSQL pool settings.
    pub database: PostgresSettings,
    /// Kafka and event delivery.
    pub kafka: KafkaSettings,
    /// The connection settings of the Kafka clients, derived from `kafka`.
    pub client: KafkaClientSettings,
    /// Where avatars are stored.
    pub avatars: AvatarsSettings,
    /// Where the worker serves `/metrics`.
    pub management: Management,
}

impl WorkerSettings {
    /// Parses and validates the variables of a worker.
    ///
    /// # Errors
    ///
    /// Returns every problem found, each naming its environment variable.
    pub fn from_args(args: &WorkerArgs) -> Result<Self, ConfigErrors> {
        let mut collector = Collector::default();
        let app_env = collector.collect("APP_ENV", app_env(args.app_env.as_deref()));
        let log_level = collector.collect("LOG_LEVEL", log_level(args.log_level.as_deref()));
        let database = database(&mut collector, &args.database, app_env);
        let kafka = KafkaSettings::parse(&mut collector, &args.kafka);
        let client = kafka.as_ref().and_then(|kafka| {
            kafka
                .client()
                .map_err(|(variable, reason)| {
                    collector.problems.push(ConfigProblem { variable, reason });
                })
                .ok()
        });
        let avatars = AvatarsSettings::parse(&mut collector, &args.avatars);
        let management = management(&mut collector, &args.management);
        if let (Some(app_env), Some(database), Some(kafka), Some(avatars)) =
            (app_env, &database, &kafka, &avatars)
        {
            rules::check_worker(
                &mut collector,
                app_env,
                database.url.as_str(),
                (kafka, avatars),
            );
        }
        let (
            Some(log_level),
            Some(database),
            Some(kafka),
            Some(client),
            Some(avatars),
            Some(management),
        ) = (log_level, database, kafka, client, avatars, management)
        else {
            return Err(ConfigErrors(collector.problems));
        };
        if !collector.problems.is_empty() {
            return Err(ConfigErrors(collector.problems));
        }
        Ok(Self {
            log_level,
            database,
            kafka,
            client,
            avatars,
            management,
        })
    }
}

/// The settings of `mail-relay`: the log filter, the database, the mail group and the heartbeat file.
#[derive(Debug, Clone)]
pub struct MailWorkerSettings {
    /// `tracing` filter directives.
    pub log_level: String,
    /// PostgreSQL pool settings.
    pub database: PostgresSettings,
    /// The sender, the SMTP relay and the key of the payloads.
    pub mail: MailSettings,
    /// The file the worker touches once per round.
    pub heartbeat_file: String,
    /// How many mails the relay is asked to send at once (`MAIL_RELAY_CONCURRENCY`). The relay
    /// runs [`mail_relay_concurrency_for`] of it: no more than its pool can serve.
    pub concurrency: usize,
    /// Where the worker serves `/metrics`.
    pub management: Management,
}

/// The mails the relay sends at once when `MAIL_RELAY_CONCURRENCY` is not set.
pub const DEFAULT_MAIL_RELAY_CONCURRENCY: usize = 8;

/// The most that `MAIL_RELAY_CONCURRENCY` may ask for.
pub const MAX_MAIL_RELAY_CONCURRENCY: usize = 64;

/// How many deliveries a pool of `max_connections` serves at once, and at least 1.
///
/// Every delivery takes a pooled connection for each statement it runs (the currency check, the lease renewal and
/// the outcome). The claim of the next delivery runs one at a time in the loop of the relay, between
/// the deliveries, so it needs no connection of its own at the same time; one connection of the pool
/// is kept free all the same, as a safety margin (the probes, a statement that waits). Deliveries
/// beyond that would only wait for the pool until `DATABASE_ACQUIRE_TIMEOUT`, fail and be tried
/// again after the retry delay.
#[must_use]
pub fn mail_relay_capacity(max_connections: u32) -> usize {
    usize::try_from(max_connections)
        .unwrap_or(usize::MAX)
        .saturating_sub(1)
        .max(1)
}

/// The deliveries the relay runs at once: `configured`, lowered to what the pool serves.
#[must_use]
pub fn mail_relay_concurrency_for(configured: usize, max_connections: u32) -> usize {
    configured.min(mail_relay_capacity(max_connections))
}

impl MailWorkerSettings {
    /// Parses and validates the variables of `mail-relay`. The payload key must be set: a relay
    /// that opened payloads with an empty key would read what no one sealed.
    ///
    /// # Errors
    ///
    /// Returns every problem found, each naming its environment variable.
    pub fn from_args(args: &MailRelayArgs) -> Result<Self, ConfigErrors> {
        let mut collector = Collector::default();
        let app_env = collector.collect("APP_ENV", app_env(args.app_env.as_deref()));
        let log_level = collector.collect("LOG_LEVEL", log_level(args.log_level.as_deref()));
        let database = database(&mut collector, &args.database, app_env);
        let mail = MailSettings::parse(&mut collector, &args.mail);
        let key = mail.as_ref().and_then(|mail| {
            collector.collect(
                "MAIL_PAYLOAD_ENCRYPTION_KEY",
                read::non_empty(mail.payload_encryption_key.expose()),
            )
        });
        let heartbeat_file = collector.collect("WORKER_HEARTBEAT_FILE", heartbeat_file(args));
        let concurrency = mail_relay_concurrency(&mut collector, args, database.as_ref());
        let management = management(&mut collector, &args.management);
        if let (Some(app_env), Some(database), Some(mail)) = (app_env, &database, &mail) {
            rules::check_mail_worker(&mut collector, app_env, database.url.as_str(), mail);
        }
        let (
            Some(log_level),
            Some(database),
            Some(mail),
            Some(_key),
            Some(heartbeat_file),
            Some(concurrency),
            Some(management),
        ) = (
            log_level,
            database,
            mail,
            key,
            heartbeat_file,
            concurrency,
            management,
        )
        else {
            return Err(ConfigErrors(collector.problems));
        };
        if !collector.problems.is_empty() {
            return Err(ConfigErrors(collector.problems));
        }
        Ok(Self {
            log_level,
            database,
            mail,
            heartbeat_file,
            concurrency,
            management,
        })
    }
}

/// The heartbeat file of the mail relay: the variable or the default, never blank.
fn heartbeat_file(args: &MailRelayArgs) -> Parsed<String> {
    read::non_empty(
        args.heartbeat_file
            .as_deref()
            .unwrap_or("/tmp/user-service-worker.heartbeat"),
    )
}

/// `MAIL_RELAY_CONCURRENCY`, refused when it was set and the pool cannot serve it. Only a value that was set is
/// refused: the default is lowered at start-up with a warning, so a small pool needs no setting.
fn mail_relay_concurrency(
    collector: &mut Collector,
    args: &MailRelayArgs,
    database: Option<&PostgresSettings>,
) -> Option<usize> {
    let concurrency = collector.collect(
        "MAIL_RELAY_CONCURRENCY",
        bounded(
            args.concurrency.as_deref(),
            DEFAULT_MAIL_RELAY_CONCURRENCY,
            1..=MAX_MAIL_RELAY_CONCURRENCY,
        ),
    )?;
    let max_connections = database.map_or(u32::MAX, |database| database.max_connections);
    let capacity = mail_relay_capacity(max_connections);
    if args.concurrency.is_some() && concurrency > capacity {
        collector.reject(
            "MAIL_RELAY_CONCURRENCY",
            format!(
                "must not be above {capacity}: DATABASE_MAX_CONNECTIONS ({max_connections}) keeps \
                 one connection free as a safety margin, and a delivery in flight \
                 needs the pool for each of its statements"
            ),
        );
    }
    Some(concurrency)
}

/// Where a worker serves `/metrics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Management {
    /// The address to listen on.
    pub host: IpAddr,
    /// The port to listen on; 0 selects any free port.
    pub port: u16,
}

fn management(collector: &mut Collector, args: &ManagementArgs) -> Option<Management> {
    let host = collector.collect("APP_HOST", host(args.app_host.as_deref()));
    let port = collector.collect(
        "APP_MANAGEMENT_PORT",
        management_port(args.app_management_port.as_deref()),
    );
    Some(Management {
        host: host?,
        port: port?,
    })
}

struct Server {
    app_env: AppEnv,
    host: IpAddr,
    port: u16,
    management_port: u16,
    log_level: String,
}

struct HttpLimits {
    health_probe_timeout: Duration,
    request_timeout: Duration,
    header_read_timeout: Duration,
    max_body_bytes: usize,
    shutdown_grace_period: Duration,
}

fn server(collector: &mut Collector, args: &ServeArgs) -> Option<Server> {
    let app_env = collector.collect("APP_ENV", app_env(args.app_env.as_deref()));
    let host = collector.collect("APP_HOST", host(args.app_host.as_deref()));
    let port = collector.collect("APP_PORT", port(args.app_port.as_deref()));
    let management_port = collector.collect(
        "APP_MANAGEMENT_PORT",
        management_port(args.app_management_port.as_deref()),
    );
    let log_level = collector.collect("LOG_LEVEL", log_level(args.log_level.as_deref()));
    Some(Server {
        app_env: app_env?,
        host: host?,
        port: port?,
        management_port: management_port?,
        log_level: log_level?,
    })
}

fn database(
    collector: &mut Collector,
    args: &DatabaseArgs,
    app_env: Option<AppEnv>,
) -> Option<PostgresSettings> {
    let url = collector.collect("DATABASE_URL", database_url(args.url.as_deref()));
    let sizes = pool_sizes(collector, args);
    let test_before_acquire = collector.collect(
        "DATABASE_TEST_BEFORE_ACQUIRE",
        parsed(
            args.test_before_acquire.as_deref(),
            true,
            "must be true or false",
        ),
    );
    let statement_cache = statement_cache(collector, args, url.as_deref(), app_env);
    let acquire = collector.collect(
        "DATABASE_ACQUIRE_TIMEOUT",
        duration(args.acquire_timeout.as_deref(), Duration::from_secs(2)),
    );
    let statement = collector.collect(
        "DATABASE_STATEMENT_TIMEOUT",
        statement_timeout(args.statement_timeout.as_deref()),
    );
    let lifetimes = connection_lifetimes(collector, args);
    let server_timeouts = server_timeouts(collector, args);
    let (max_connections, min_connections) = sizes?;
    let (idle_timeout, max_lifetime) = lifetimes?;
    let (lock_timeout, idle_in_transaction_timeout) = server_timeouts?;
    Some(PostgresSettings {
        url: url?,
        max_connections,
        min_connections,
        test_before_acquire: test_before_acquire?,
        statement_cache_capacity: statement_cache?,
        acquire_timeout: acquire?,
        idle_timeout,
        max_lifetime,
        lock_timeout,
        idle_in_transaction_timeout,
        statement_timeout: statement?,
    })
}

/// `DATABASE_STATEMENT_CACHE_CAPACITY`, checked against `DATABASE_POOLED` and the pooler guess.
fn statement_cache(
    collector: &mut Collector,
    args: &DatabaseArgs,
    url: Option<&str>,
    app_env: Option<AppEnv>,
) -> Option<usize> {
    let capacity = collector.collect(
        "DATABASE_STATEMENT_CACHE_CAPACITY",
        bounded(
            args.statement_cache_capacity.as_deref(),
            DEFAULT_STATEMENT_CACHE_CAPACITY,
            0..=1000,
        ),
    );
    let pooled = collector.collect("DATABASE_POOLED", declared_pooled(args.pooled.as_deref()));
    if let (Some(url), Some(capacity), Some(pooled)) = (url, capacity, pooled) {
        collector.collect(
            "DATABASE_STATEMENT_CACHE_CAPACITY",
            statement_cache_behind_pooler(url, capacity, pooled, app_env == Some(AppEnv::Prod)),
        );
    }
    capacity
}

/// `DATABASE_POOLED`: whether `DATABASE_URL` goes through the pooler, when the deployment says so.
/// Absent or empty, the guess from the host name and the port decides ([`is_pooled`]).
fn declared_pooled(raw: Option<&str>) -> Parsed<Option<bool>> {
    raw.filter(|value| !value.trim().is_empty())
        .map(|value| parsed(Some(value), false, "must be true or false"))
        .transpose()
}

/// Refuses a statement cache of 0 behind the pooler: sqlx then sends unnamed prepared statements,
/// which `PgBouncer` in transaction mode does not track, and a burst of clients meets 08P01 ("bind
/// message supplies N parameters, but prepared statement requires M") and 26000 ("unnamed prepared
/// statement does not exist"). A direct connection may turn the cache off. In prod the cache may be
/// off only when the deployment declares `DATABASE_POOLED=false`: the guess from the host name must
/// not be what keeps a pooled connection safe.
fn statement_cache_behind_pooler(
    url: &str,
    capacity: usize,
    declared: Option<bool>,
    prod: bool,
) -> Parsed<()> {
    if capacity != 0 {
        return Ok(());
    }
    if is_pooled(url, declared) == Ok(true) {
        return Err(
            "must not be 0 when DATABASE_URL goes through the pooler: unnamed prepared \
            statements fail in PgBouncer transaction mode (use 1 to 1000)"
                .to_owned(),
        );
    }
    if prod && declared != Some(false) {
        return Err(
            "must not be 0 in prod unless DATABASE_POOLED=false declares a direct connection: \
            unnamed prepared statements fail in PgBouncer transaction mode"
                .to_owned(),
        );
    }
    Ok(())
}

/// How long a connection may idle in the pool and how long it lives, each from 1 second to 24 hours.
fn connection_lifetimes(
    collector: &mut Collector,
    args: &DatabaseArgs,
) -> Option<(Duration, Duration)> {
    let range = Duration::from_secs(1)..=Duration::from_hours(24);
    let idle = collector.collect(
        "DATABASE_IDLE_TIMEOUT",
        duration_between(
            args.idle_timeout.as_deref(),
            DEFAULT_IDLE_TIMEOUT,
            &range,
            "must be a duration from 1s to 24h",
        ),
    );
    let lifetime = collector.collect(
        "DATABASE_MAX_LIFETIME",
        duration_between(
            args.max_lifetime.as_deref(),
            DEFAULT_MAX_LIFETIME,
            &range,
            "must be a duration from 1s to 24h",
        ),
    );
    Some((idle?, lifetime?))
}

/// `lock_timeout` and `idle_in_transaction_session_timeout`: like the statement timeout, PostgreSQL
/// reads 0 as "no timeout" and refuses more than about 24.8 days.
fn server_timeouts(collector: &mut Collector, args: &DatabaseArgs) -> Option<(Duration, Duration)> {
    let range = MIN_STATEMENT_TIMEOUT..=MAX_STATEMENT_TIMEOUT;
    let lock = collector.collect(
        "DATABASE_LOCK_TIMEOUT",
        duration_between(
            args.lock_timeout.as_deref(),
            DEFAULT_LOCK_TIMEOUT,
            &range,
            "must be a duration from 1ms to 24d",
        ),
    );
    let idle_in_transaction = collector.collect(
        "DATABASE_IDLE_IN_TRANSACTION_TIMEOUT",
        duration_between(
            args.idle_in_transaction_timeout.as_deref(),
            DEFAULT_IDLE_IN_TRANSACTION_TIMEOUT,
            &range,
            "must be a duration from 1ms to 24d",
        ),
    );
    Some((lock?, idle_in_transaction?))
}

/// The most and the fewest connections of the pool; the fewest never exceeds the most.
fn pool_sizes(collector: &mut Collector, args: &DatabaseArgs) -> Option<(u32, u32)> {
    let max = collector.collect(
        "DATABASE_MAX_CONNECTIONS",
        bounded(args.max_connections.as_deref(), 10, 1..=100),
    );
    let min = collector.collect(
        "DATABASE_MIN_CONNECTIONS",
        bounded(args.min_connections.as_deref(), 0, 0..=100),
    );
    let (max, min) = (max?, min?);
    if min > max {
        collector.reject(
            "DATABASE_MIN_CONNECTIONS",
            "must not be above DATABASE_MAX_CONNECTIONS",
        );
        return None;
    }
    Some((max, min))
}

/// The pool settings of a command that needs no other setting, held to the rules of `environment`
/// (`APP_ENV`): production refuses an unencrypted connection.
///
/// # Errors
///
/// Every invalid variable.
pub(crate) fn database_settings_in(
    environment: Option<&str>,
    args: &DatabaseArgs,
) -> Result<PostgresSettings, ConfigErrors> {
    let mut collector = Collector::default();
    let app_env = collector.collect("APP_ENV", app_env(environment));
    let settings = database(&mut collector, args, app_env);
    if let (Some(AppEnv::Prod), Some(found)) = (app_env, &settings) {
        rules::database_password(&mut collector, "DATABASE_URL", &found.url);
        rules::database_transport(&mut collector, "DATABASE_URL", &found.url);
    }
    settings
        .filter(|_settings| collector.problems.is_empty())
        .ok_or(ConfigErrors(collector.problems))
}

/// The PostgreSQL settings of a command that reads no other variable.
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn database_settings(args: &DatabaseArgs) -> Result<PostgresSettings, ConfigErrors> {
    let mut collector = Collector::default();
    database(&mut collector, args, Some(AppEnv::Dev)).ok_or(ConfigErrors(collector.problems))
}

fn http_limits(collector: &mut Collector, args: &ServeArgs) -> Option<HttpLimits> {
    let probe = collector.collect(
        "HEALTH_PROBE_TIMEOUT",
        duration(args.health_probe_timeout.as_deref(), Duration::from_secs(3)),
    );
    let request = collector.collect(
        "HTTP_REQUEST_TIMEOUT",
        duration(
            args.http_request_timeout.as_deref(),
            Duration::from_secs(10),
        ),
    );
    let header_read = collector.collect(
        "HTTP_HEADER_READ_TIMEOUT",
        duration(
            args.http_header_read_timeout.as_deref(),
            Duration::from_secs(10),
        ),
    );
    let body = collector.collect(
        "HTTP_MAX_BODY_BYTES",
        bounded(
            args.http_max_body_bytes.as_deref(),
            65_536,
            1_024..=10_485_760,
        ),
    );
    let grace = collector.collect(
        "SHUTDOWN_GRACE_PERIOD",
        duration(
            args.shutdown_grace_period.as_deref(),
            Duration::from_secs(10),
        ),
    );
    Some(HttpLimits {
        health_probe_timeout: probe?,
        request_timeout: request?,
        header_read_timeout: header_read?,
        max_body_bytes: body?,
        shutdown_grace_period: grace?,
    })
}

fn app_env(raw: Option<&str>) -> Parsed<AppEnv> {
    match raw {
        None | Some("prod") => Ok(AppEnv::Prod),
        Some("dev") => Ok(AppEnv::Dev),
        Some("test") => Ok(AppEnv::Test),
        Some(_) => Err("must be one of dev, test, prod".to_owned()),
    }
}

fn host(raw: Option<&str>) -> Parsed<IpAddr> {
    parsed(
        raw,
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        "must be an IP address",
    )
}

fn port(raw: Option<&str>) -> Parsed<u16> {
    parsed(raw, 8081, "must be an integer from 0 to 65535")
}

fn management_port(raw: Option<&str>) -> Parsed<u16> {
    parsed(raw, 9090, "must be an integer from 0 to 65535")
}

fn log_level(raw: Option<&str>) -> Parsed<String> {
    let directives = raw.unwrap_or("info");
    EnvFilter::try_new(directives)
        .map(|_filter| directives.to_owned())
        .map_err(|_error| "must be valid tracing filter directives, for example info".to_owned())
}

fn database_url(raw: Option<&str>) -> Parsed<String> {
    let url = required(raw)?;
    let scheme_ok = url.starts_with("postgres://") || url.starts_with("postgresql://");
    if scheme_ok && PgConnectOptions::from_str(&url).is_ok() {
        Ok(url)
    } else {
        Err("must be a postgres:// or postgresql:// URL".to_owned())
    }
}

fn required(raw: Option<&str>) -> Parsed<String> {
    match raw {
        None => Err("is required".to_owned()),
        Some(value) if value.trim().is_empty() => Err("must not be empty".to_owned()),
        Some(value) => Ok(value.to_owned()),
    }
}

fn duration(raw: Option<&str>, default: Duration) -> Parsed<Duration> {
    raw.map_or(Ok(default), |value| {
        humantime::parse_duration(value)
            .map_err(|_error| "must be a duration such as 500ms, 2s or 1m".to_owned())
    })
}

/// `DATABASE_STATEMENT_TIMEOUT`: PostgreSQL reads 0 as "no timeout" and refuses more than about
/// 24.8 days, so the value must lie between 1 millisecond and 24 days.
fn statement_timeout(raw: Option<&str>) -> Parsed<Duration> {
    duration_between(
        raw,
        Duration::from_secs(5),
        &(MIN_STATEMENT_TIMEOUT..=MAX_STATEMENT_TIMEOUT),
        "must be a duration from 1ms to 24d",
    )
}

fn duration_between(
    raw: Option<&str>,
    default: Duration,
    range: &RangeInclusive<Duration>,
    reason: &str,
) -> Parsed<Duration> {
    let value = duration(raw, default)?;
    if range.contains(&value) {
        Ok(value)
    } else {
        Err(reason.to_owned())
    }
}

fn parsed<T: FromStr>(raw: Option<&str>, default: T, reason: &str) -> Parsed<T> {
    raw.map_or(Ok(default), |value| {
        value.parse().map_err(|_error| reason.to_owned())
    })
}

fn bounded<T>(raw: Option<&str>, default: T, bounds: RangeInclusive<T>) -> Parsed<T>
where
    T: FromStr + PartialOrd + Display,
{
    let reason = format!(
        "must be an integer from {} to {}",
        bounds.start(),
        bounds.end()
    );
    let value = parsed(raw, default, &reason)?;
    if bounds.contains(&value) {
        Ok(value)
    } else {
        Err(reason)
    }
}

#[cfg(test)]
mod tests;
