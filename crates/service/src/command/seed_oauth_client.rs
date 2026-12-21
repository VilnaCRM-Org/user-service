//! `service seed-oauth-client`: creates the OAuth client of the test runs.
//!
//! It exists only in a binary built with the `test-fixtures` feature (and in the unit tests) and
//! refuses to run unless `APP_ENV` names a test, Schemathesis or load environment, so production
//! can neither contain nor run it (FR-36).
//!
//! The client is the one of the PHP command `app:seed-test-oauth-client`: the same identifier and
//! secret, so the committed Schemathesis and load scripts keep working. The PHP client also held
//! the password grant; it is gone with #472. Running the command again replaces the client.

use std::io::Write;
use std::process::ExitCode;

use clap::Args;
use oauth_domain::client::{Client, ClientId, RedirectUri};
use oauth_domain::grant::Grant;
use oauth_domain::repository::ClientRepository;
use oauth_domain::scope::Scope;
use oauth_domain::secret::ClientSecretHasher;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use shared_domain::BoxError;
use shared_infrastructure::persistence::connect_lazy_as;

use crate::cli::DatabaseArgs;
use crate::command::{self, REJECTED, serve};
use crate::config::database_settings;
use shared_infrastructure::persistence::PostgresSettings;

/// The identifier of the seeded client.
pub const CLIENT_ID: &str = "dc0bc6323f16fecd4224a3860ca894c5";

/// The name of the seeded client.
pub const CLIENT_NAME: &str = "Schemathesis Client";

/// The secret of the seeded client: a fixture that opens nothing outside a test environment.
pub const CLIENT_SECRET: &str = "8897b24436ac63e457fbd7d0bd5b678686c0cb214ef92fa9e8464fc7";

/// The redirect URI of the seeded client.
pub const REDIRECT_URI: &str = "https://example.com";

/// The environments the command runs in.
const ALLOWED: [&str; 3] = ["test", "schemathesis", "load"];

/// Arguments of `seed-oauth-client`.
#[derive(Debug, Clone, Default, Args)]
pub struct SeedOauthClientArgs {
    /// The environment the command runs in: `test`, `schemathesis` or `load`; anything else
    /// (a missing value included) makes the command refuse.
    #[arg(long = "app-env", env = "APP_ENV", hide_env_values = true)]
    pub app_env: Option<String>,
    /// Settings of the PostgreSQL pool.
    #[command(flatten)]
    pub database: DatabaseArgs,
}

/// The command ran outside a test, Schemathesis or load environment.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`service seed-oauth-client` runs only with APP_ENV set to test, schemathesis or load (APP_ENV is {found})"
)]
pub struct Refused {
    /// The value of `APP_ENV`, or `unset`.
    pub found: String,
}

/// Accepts the environment of the command.
///
/// # Errors
///
/// [`Refused`] for any value but `test`, `schemathesis` and `load`, and when it is not set.
pub fn ensure_fixture_environment(app_env: Option<&str>) -> Result<(), Refused> {
    match app_env {
        Some(name) if ALLOWED.contains(&name) => Ok(()),
        other => Err(Refused {
            found: other.map_or_else(|| "unset".to_owned(), str::to_owned),
        }),
    }
}

/// The client that the command creates, its secret stored through `hasher`.
///
/// # Errors
///
/// An error when a fixture constant is not accepted by the model, which a test rules out.
pub fn fixture_client(hasher: &dyn ClientSecretHasher) -> Result<Client, BoxError> {
    Ok(Client::new(
        ClientId::parse(CLIENT_ID)?,
        CLIENT_NAME.to_owned(),
        Some(hasher.hash(CLIENT_SECRET)),
    )
    .with_redirect_uris(vec![RedirectUri::parse(REDIRECT_URI)?])
    .with_grants(vec![Grant::AuthorizationCode, Grant::RefreshToken])
    .with_scopes(vec![Scope::Email, Scope::Profile]))
}

/// Creates the fixture client, or replaces it, and returns its identifier.
async fn seed(
    clients: &dyn ClientRepository,
    hasher: &dyn ClientSecretHasher,
) -> Result<ClientId, BoxError> {
    let client = fixture_client(hasher)?;
    clients.save(&client).await?;
    Ok(client.id)
}

fn execute(settings: &PostgresSettings) -> Result<ClientId, BoxError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _entered = runtime.enter();
    let clients = PgClientRepository::new(connect_lazy_as(settings, "seed-oauth-client")?);
    runtime.block_on(seed(&clients, &Sha256ClientSecrets::new()))
}

/// Creates the client and prints `seeded OAuth client <id>`: 0 on success, 1 when the database
/// fails and 2 when the environment is not a fixture environment or the configuration is invalid.
pub fn run(args: &SeedOauthClientArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> ExitCode {
    if let Err(refused) = ensure_fixture_environment(args.app_env.as_deref()) {
        let _written = writeln!(stderr, "error: {refused}");
        return ExitCode::from(REJECTED);
    }
    let settings = match database_settings(&args.database) {
        Ok(settings) => settings,
        Err(errors) => return serve::reject(&errors),
    };
    report(execute(&settings), stdout, stderr)
}

/// Prints the identifier of the seeded client, or the failure.
fn report(
    outcome: Result<ClientId, BoxError>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    match outcome {
        Ok(id) => writeln!(stdout, "seeded OAuth client {id}").map_or_else(
            |error| command::failure(&error, stderr),
            |()| ExitCode::SUCCESS,
        ),
        Err(error) => command::failure(&*error, stderr),
    }
}

#[cfg(test)]
mod tests;
