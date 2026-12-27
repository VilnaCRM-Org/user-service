//! The command line of the service binary.
//!
//! Every setting is an `Option<String>` bound to its environment variable, so clap never rejects a
//! value: [`crate::config::Config::from_args`] parses and validates all of them and names the
//! variable of every problem. `--help` names each variable and never prints a value.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::command::register_oauth_client::RegisterOauthClientArgs;
#[cfg(any(test, feature = "test-fixtures"))]
use crate::command::seed_oauth_client::SeedOauthClientArgs;
#[cfg(feature = "test-fixtures")]
use crate::command::seed_schemathesis::SeedSchemathesisArgs;
use crate::config::app::AppArgs;
use crate::config::auth::AuthArgs;
use crate::config::avatars::AvatarsArgs;
use crate::config::flags::FlagsArgs;
use crate::config::gateway::GatewayArgs;
use crate::config::kafka::KafkaArgs;
use crate::config::limits::{LimitsArgs, RateLimitsArgs};
use crate::config::mail::MailArgs;
use crate::config::passkey::PasskeyArgs;
use crate::config::social::SocialArgs;
use crate::config::tokens::TokensArgs;
use crate::config::valkey::ValkeyArgs;

/// Service binary of the template: serves the API and runs the maintenance commands.
#[derive(Debug, Parser)]
#[command(name = "service", version, about)]
pub struct Cli {
    /// The command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// The commands of the binary.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Validate the configuration, start logging, serve until SIGTERM or SIGINT, then drain.
    Serve(ServeArgs),
    /// Wait for the database and apply the pending migrations, or revert the last one.
    Migrate(MigrateArgs),
    /// Validate the configuration of `serve` without opening a socket or contacting a dependency.
    CheckConfig(ServeArgs),
    /// Write the REST API contract (YAML) to a file or to standard output.
    OpenapiExport(ExportArgs),
    /// Write the GraphQL schema (SDL) to a file or to standard output.
    GraphqlExport(ExportArgs),
    /// Write the route file of the API gateway (JSON, derived from the REST API contract) to a file or to standard output.
    RoutesExport(ExportArgs),
    /// Ask a running service whether it is alive (on the loopback interface or the `APP_HOST` address).
    Healthcheck(HealthcheckArgs),
    /// Publish the unpublished outbox rows to Kafka until stopped.
    OutboxRelay(WorkerArgs),
    /// Send the pending mails over SMTP until stopped.
    MailRelay(MailRelayArgs),
    /// Consume the domain events and run their subscribers until stopped.
    Consume(WorkerArgs),
    /// Delete the expired and the published rows that are past their retention.
    Reap(ReapArgs),
    /// Republish the messages of a dead-letter topic.
    Redrive(RedriveArgs),
    /// Publish the outbox rows of a time range again.
    ReplayOutbox(ReplayArgs),
    /// Create or update one confidential OAuth client that asks tokens for itself (`client_credentials`).
    RegisterOauthClient(RegisterOauthClientArgs),
    /// Create the OAuth client of the Schemathesis, load and end-to-end runs (test fixtures only).
    #[cfg(any(test, feature = "test-fixtures"))]
    SeedOauthClient(SeedOauthClientArgs),
    /// Create the two accounts that the Schemathesis run acts on (test fixtures only).
    #[cfg(feature = "test-fixtures")]
    SeedSchemathesis(SeedSchemathesisArgs),
}

impl Command {
    /// The name of the subcommand as it is typed.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Serve(_) => "serve",
            Self::Migrate(_) => "migrate",
            Self::CheckConfig(_) => "check-config",
            Self::OpenapiExport(_) => "openapi-export",
            Self::GraphqlExport(_) => "graphql-export",
            Self::RoutesExport(_) => "routes-export",
            Self::Healthcheck(_) => "healthcheck",
            Self::OutboxRelay(_) => "outbox-relay",
            Self::MailRelay(_) => "mail-relay",
            Self::Consume(_) => "consume",
            Self::Reap(_) => "reap",
            Self::Redrive(_) => "redrive",
            Self::ReplayOutbox(_) => "replay-outbox",
            Self::RegisterOauthClient(_) => "register-oauth-client",
            #[cfg(any(test, feature = "test-fixtures"))]
            Self::SeedOauthClient(_) => "seed-oauth-client",
            #[cfg(feature = "test-fixtures")]
            Self::SeedSchemathesis(_) => "seed-schemathesis",
        }
    }
}

/// Arguments of `reap`.
#[derive(Debug, Clone, Args)]
pub struct ReapArgs {
    /// The worker settings.
    #[command(flatten)]
    pub worker: WorkerArgs,
    /// Delete only the rows that ended before this instant (RFC 3339, not in the future); now when absent.
    #[arg(long)]
    pub before: Option<String>,
}

/// Arguments of `redrive`.
#[derive(Debug, Clone, Args)]
pub struct RedriveArgs {
    /// The worker settings.
    #[command(flatten)]
    pub worker: WorkerArgs,
    /// The topic whose dead-letter topic is read.
    #[arg(long)]
    pub topic: String,
    /// The most messages to republish.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub limit: u32,
    /// List the messages without republishing them.
    #[arg(long)]
    pub dry_run: bool,
    /// Publish from the oldest dead letter although the redrive group holds no committed offset.
    #[arg(long)]
    pub from_oldest: bool,
}

/// Where a worker serves `/metrics`: the same variables as `serve`.
#[derive(Debug, Clone, Default, Args)]
pub struct ManagementArgs {
    /// IP address of the management listener (default `0.0.0.0`).
    #[arg(long = "app-host", env = "APP_HOST", hide_env_values = true)]
    pub app_host: Option<String>,
    /// TCP port of the management listener that serves `/metrics`, 0 to 65535; 0 selects any free
    /// port (default 9090).
    #[arg(
        long = "app-management-port",
        env = "APP_MANAGEMENT_PORT",
        hide_env_values = true
    )]
    pub app_management_port: Option<String>,
}

/// Settings of the worker commands: the log filter, the database, Kafka, the avatar storage and
/// the management listener.
#[derive(Debug, Clone, Default, Args)]
pub struct WorkerArgs {
    /// Deployment environment: `dev`, `test` or `prod` (default `prod`); in `prod` the secrets of
    /// the worker must be production values.
    #[arg(long = "app-env", env = "APP_ENV", hide_env_values = true)]
    pub app_env: Option<String>,
    /// `tracing` filter directives of the log output (default `info`).
    #[arg(long = "log-level", env = "LOG_LEVEL", hide_env_values = true)]
    pub log_level: Option<String>,
    /// Settings of the PostgreSQL pool.
    #[command(flatten)]
    pub database: DatabaseArgs,
    /// Kafka and event delivery.
    #[command(flatten)]
    pub kafka: KafkaArgs,
    /// Where avatars are stored: the subscriber of a deleted account removes the object.
    #[command(flatten)]
    pub avatars: AvatarsArgs,
    /// Where the worker serves `/metrics`.
    #[command(flatten)]
    pub management: ManagementArgs,
}

/// Settings of `mail-relay`: the log filter, the database, the SMTP relay with the key of the mail
/// payloads, and the heartbeat file of the worker.
#[derive(Debug, Clone, Default, Args)]
pub struct MailRelayArgs {
    /// Deployment environment: `dev`, `test` or `prod` (default `prod`); in `prod` the secrets of
    /// the worker must be production values.
    #[arg(long = "app-env", env = "APP_ENV", hide_env_values = true)]
    pub app_env: Option<String>,
    /// `tracing` filter directives of the log output (default `info`).
    #[arg(long = "log-level", env = "LOG_LEVEL", hide_env_values = true)]
    pub log_level: Option<String>,
    /// Settings of the PostgreSQL pool.
    #[command(flatten)]
    pub database: DatabaseArgs,
    /// The sender, the SMTP relay and the key of the payloads.
    #[command(flatten)]
    pub mail: MailArgs,
    /// The file the worker touches once per round (default `/tmp/user-service-worker.heartbeat`).
    #[arg(
        long = "worker-heartbeat-file",
        env = "WORKER_HEARTBEAT_FILE",
        hide_env_values = true
    )]
    pub heartbeat_file: Option<String>,
    /// How many mails the relay sends at once, from 1 to 64 (default 8). Every delivery in flight
    /// needs the pool, and one connection is kept free as a safety margin, so a value above
    /// `DATABASE_MAX_CONNECTIONS` minus one is refused when it is set, and the default is lowered to that when the pool is smaller. The limit never drops below
    /// 1: with a pool of one connection the relay still sends one mail at a time, and
    /// `MAIL_RELAY_CONCURRENCY=1` is accepted.
    #[arg(
        long = "mail-relay-concurrency",
        env = "MAIL_RELAY_CONCURRENCY",
        hide_env_values = true
    )]
    pub concurrency: Option<String>,
    /// Where the worker serves `/metrics`.
    #[command(flatten)]
    pub management: ManagementArgs,
}

/// Arguments of `replay-outbox`.
#[derive(Debug, Clone, Args)]
pub struct ReplayArgs {
    /// The worker settings.
    #[command(flatten)]
    pub worker: WorkerArgs,
    /// First instant of the range (RFC 3339).
    #[arg(long)]
    pub from: String,
    /// Last instant of the range (RFC 3339).
    #[arg(long)]
    pub to: String,
}

/// What `service migrate` does besides applying the pending migrations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum MigrateAction {
    /// Revert the most recently applied migration.
    Revert,
}

/// Settings of the PostgreSQL pool.
#[derive(Debug, Clone, Default, Args)]
pub struct DatabaseArgs {
    /// `postgres://` or `postgresql://` URL of the database (required).
    #[arg(long = "database-url", env = "DATABASE_URL", hide_env_values = true)]
    pub url: Option<String>,
    /// Upper bound of open connections, 1 to 100 (default 10).
    #[arg(
        long = "database-max-connections",
        env = "DATABASE_MAX_CONNECTIONS",
        hide_env_values = true
    )]
    pub max_connections: Option<String>,
    /// Connections the pool keeps open when idle, 0 to the maximum (default 0).
    #[arg(
        long = "database-min-connections",
        env = "DATABASE_MIN_CONNECTIONS",
        hide_env_values = true
    )]
    pub min_connections: Option<String>,
    /// Whether the pool pings an idle connection before it hands it out, `true` or `false`
    /// (default `true`).
    #[arg(
        long = "database-test-before-acquire",
        env = "DATABASE_TEST_BEFORE_ACQUIRE",
        hide_env_values = true
    )]
    pub test_before_acquire: Option<String>,
    /// Prepared statements each connection keeps, 0 to 1000; 0 turns the cache off and is refused when the URL goes through the pooler (default 100).
    #[arg(
        long = "database-statement-cache-capacity",
        env = "DATABASE_STATEMENT_CACHE_CAPACITY",
        hide_env_values = true
    )]
    pub statement_cache_capacity: Option<String>,
    /// Whether `DATABASE_URL` goes through the pooler, `true` or `false`; it overrides the guess
    /// from the host name and the port. In `prod` a statement cache of 0 needs `false`.
    #[arg(
        long = "database-pooled",
        env = "DATABASE_POOLED",
        hide_env_values = true
    )]
    pub pooled: Option<String>,
    /// How long a caller waits for a free connection (default 2s).
    #[arg(
        long = "database-acquire-timeout",
        env = "DATABASE_ACQUIRE_TIMEOUT",
        hide_env_values = true
    )]
    pub acquire_timeout: Option<String>,
    /// `lock_timeout` of every connection, 1ms to 24d (default 5s).
    #[arg(
        long = "database-lock-timeout",
        env = "DATABASE_LOCK_TIMEOUT",
        hide_env_values = true
    )]
    pub lock_timeout: Option<String>,
    /// `idle_in_transaction_session_timeout` of every connection, 1ms to 24d (default 30s).
    #[arg(
        long = "database-idle-in-transaction-timeout",
        env = "DATABASE_IDLE_IN_TRANSACTION_TIMEOUT",
        hide_env_values = true
    )]
    pub idle_in_transaction_timeout: Option<String>,
    /// How long an idle connection stays in the pool, 1s to 24h (default 5m).
    #[arg(
        long = "database-idle-timeout",
        env = "DATABASE_IDLE_TIMEOUT",
        hide_env_values = true
    )]
    pub idle_timeout: Option<String>,
    /// How long a connection lives before the pool replaces it, 1s to 24h (default 30m).
    #[arg(
        long = "database-max-lifetime",
        env = "DATABASE_MAX_LIFETIME",
        hide_env_values = true
    )]
    pub max_lifetime: Option<String>,
    /// `statement_timeout` of every connection (default 5s).
    #[arg(
        long = "database-statement-timeout",
        env = "DATABASE_STATEMENT_TIMEOUT",
        hide_env_values = true
    )]
    pub statement_timeout: Option<String>,
}

/// Settings of `serve` and `check-config`: every service variable.
#[derive(Debug, Clone, Default, Args)]
pub struct ServeArgs {
    /// Deployment environment: `dev`, `test` or `prod` (default `prod`).
    #[arg(long = "app-env", env = "APP_ENV", hide_env_values = true)]
    pub app_env: Option<String>,
    /// IP address to listen on (default `0.0.0.0`).
    #[arg(long = "app-host", env = "APP_HOST", hide_env_values = true)]
    pub app_host: Option<String>,
    /// TCP port to listen on, 0 to 65535; 0 selects any free port (default 8081).
    #[arg(long = "app-port", env = "APP_PORT", hide_env_values = true)]
    pub app_port: Option<String>,
    /// TCP port of the management listener that serves `/metrics`, 0 to 65535; 0 selects any free
    /// port (default 9090).
    #[arg(
        long = "app-management-port",
        env = "APP_MANAGEMENT_PORT",
        hide_env_values = true
    )]
    pub app_management_port: Option<String>,
    /// `tracing` filter directives of the log output (default `info`).
    #[arg(long = "log-level", env = "LOG_LEVEL", hide_env_values = true)]
    pub log_level: Option<String>,
    /// Settings of the PostgreSQL pool.
    #[command(flatten)]
    pub database: DatabaseArgs,
    /// Timeout of one health probe (default 3s).
    #[arg(
        long = "health-probe-timeout",
        env = "HEALTH_PROBE_TIMEOUT",
        hide_env_values = true
    )]
    pub health_probe_timeout: Option<String>,
    /// Budget of one HTTP request (default 10s).
    #[arg(
        long = "http-request-timeout",
        env = "HTTP_REQUEST_TIMEOUT",
        hide_env_values = true
    )]
    pub http_request_timeout: Option<String>,
    /// Time a client gets to send the head of a request before the connection is closed
    /// (default 10s).
    #[arg(
        long = "http-header-read-timeout",
        env = "HTTP_HEADER_READ_TIMEOUT",
        hide_env_values = true
    )]
    pub http_header_read_timeout: Option<String>,
    /// Largest accepted request body in bytes, 1024 to 10485760 (default 65536).
    #[arg(
        long = "http-max-body-bytes",
        env = "HTTP_MAX_BODY_BYTES",
        hide_env_values = true
    )]
    pub http_max_body_bytes: Option<String>,
    /// How long in-flight requests may finish after a termination signal (default 10s).
    #[arg(
        long = "shutdown-grace-period",
        env = "SHUTDOWN_GRACE_PERIOD",
        hide_env_values = true
    )]
    pub shutdown_grace_period: Option<String>,
    /// Application identity, public URLs and CORS.
    #[command(flatten)]
    pub app: AppArgs,
    /// Valkey connection and read cache.
    #[command(flatten)]
    pub valkey: ValkeyArgs,
    /// Token issuer, sessions, lockout and keys.
    #[command(flatten)]
    pub auth: AuthArgs,
    /// Token lifetimes and lengths.
    #[command(flatten)]
    pub tokens: TokensArgs,
    /// Social sign-in providers.
    #[command(flatten)]
    pub social: SocialArgs,
    /// Passkey relying party.
    #[command(flatten)]
    pub passkey: PasskeyArgs,
    /// Avatar storage and limits.
    #[command(flatten)]
    pub avatars: AvatarsArgs,
    /// Mail sender and SMTP relay.
    #[command(flatten)]
    pub mail: MailArgs,
    /// Kafka and event delivery.
    #[command(flatten)]
    pub kafka: KafkaArgs,
    /// Feature flags.
    #[command(flatten)]
    pub flags: FlagsArgs,
    /// Batch limits.
    #[command(flatten)]
    pub limits: LimitsArgs,
    /// The in-app rate limiters.
    #[command(flatten)]
    pub rate_limits: RateLimitsArgs,
    /// Gateway trust.
    #[command(flatten)]
    pub gateway: GatewayArgs,
}

/// Settings of `migrate` and `migrate revert`.
#[derive(Debug, Clone, Args)]
pub struct MigrateArgs {
    /// Deployment environment: `dev`, `test` or `prod` (default `prod`); in `prod` the database
    /// connection must be encrypted.
    #[arg(long = "app-env", env = "APP_ENV", hide_env_values = true)]
    pub app_env: Option<String>,
    /// Settings of the PostgreSQL pool.
    #[command(flatten)]
    pub database: DatabaseArgs,
    /// Direct (not pooled) URL that the migrations use; `DATABASE_URL` when absent. A host that
    /// names the pooler is refused.
    #[arg(
        long = "migration-url",
        env = "DATABASE_MIGRATION_URL",
        hide_env_values = true
    )]
    pub migration_url: Option<String>,
    /// How long to wait for the database, one attempt per second (default 30s).
    #[arg(
        long = "wait-timeout",
        env = "DATABASE_WAIT_TIMEOUT",
        hide_env_values = true
    )]
    pub wait_timeout: Option<String>,
    /// Revert instead of apply.
    #[command(subcommand)]
    pub action: Option<MigrateAction>,
}

/// Arguments of `openapi-export` and `graphql-export`.
#[derive(Debug, Clone, Args)]
pub struct ExportArgs {
    /// File to write; standard output when absent.
    #[arg(long)]
    pub output: Option<PathBuf>,
}

/// Arguments of `healthcheck`.
#[derive(Debug, Clone, Args)]
pub struct HealthcheckArgs {
    /// TCP port of the service (default 8081).
    #[arg(long = "port", env = "APP_PORT", hide_env_values = true)]
    pub port: Option<String>,
    /// IP address the service listens on; the loopback interface is probed when it is an
    /// unspecified address such as `0.0.0.0` (default `127.0.0.1`).
    #[arg(long = "host", env = "APP_HOST", hide_env_values = true)]
    pub host: Option<String>,
    /// Check the heartbeat file of a worker (`outbox-relay`, `consume`) instead of the HTTP service.
    #[arg(long)]
    pub worker: bool,
    /// The heartbeat file of the worker (default `/tmp/user-service-worker.heartbeat`).
    #[arg(
        long = "heartbeat-file",
        env = "WORKER_HEARTBEAT_FILE",
        hide_env_values = true
    )]
    pub heartbeat_file: Option<String>,
    /// Seconds after which the heartbeat counts as stale (default 60).
    #[arg(
        long = "heartbeat-max-age",
        env = "WORKER_HEARTBEAT_MAX_AGE_SECONDS",
        hide_env_values = true
    )]
    pub heartbeat_max_age: Option<String>,
}

#[cfg(test)]
mod tests;
