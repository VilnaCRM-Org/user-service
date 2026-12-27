//! `service register-oauth-client --name`: creates or updates one confidential client that asks
//! tokens for itself.
//!
//! No person has access to the database of the cluster, so a client of another service, or of the
//! post-deploy gate of the test environment, is registered by a Job of the chart. The client holds
//! the `client_credentials` grant only and no redirect URI, so it can never act for a user. The
//! secret is stored as its digest and is never printed.
//!
//! Running the command again is harmless: the client gets the secret and the scopes of the call,
//! and a client that was switched off stays off. A client with another name is not touched, so a
//! mistyped identifier never takes a client over.

use std::io::Write;
use std::process::ExitCode;

use clap::Args;
use oauth_domain::client::{Client, ClientId};
use oauth_domain::grant::Grant;
use oauth_domain::repository::ClientRepository;
use oauth_domain::scope::Scope;
use oauth_domain::secret::ClientSecretHasher;
use oauth_infrastructure::persistence::client::PgClientRepository;
use oauth_infrastructure::secret::Sha256ClientSecrets;
use shared_domain::BoxError;
use shared_infrastructure::persistence::{PostgresSettings, connect_lazy_as};

use crate::cli::DatabaseArgs;
use crate::command::{self, REJECTED, serve};
use crate::config::database_settings_in;

/// The shortest secret that is accepted: it is stored as a plain digest, so it must be random and
/// long, never a password that a person chose.
pub const MIN_SECRET_LENGTH: usize = 32;

/// Arguments of `register-oauth-client`.
#[derive(Clone, Args)]
pub struct RegisterOauthClientArgs {
    /// The environment, as for `serve`: `prod` refuses an unencrypted connection to the database.
    #[arg(long = "app-env", env = "APP_ENV", hide_env_values = true)]
    pub app_env: Option<String>,
    /// The identifier of the client: 1 to 32 letters, digits, `-`, `_` or `.` (required).
    #[arg(long = "client-id", env = "REGISTER_CLIENT_ID", hide_env_values = true)]
    pub client_id: Option<String>,
    /// The secret of the client, at least 32 random characters (required).
    #[arg(
        long = "client-secret",
        env = "REGISTER_CLIENT_SECRET",
        hide_env_values = true
    )]
    pub client_secret: Option<String>,
    /// The name of the client. An existing client with another name is not changed.
    #[arg(long)]
    pub name: String,
    /// The scopes the client may ask for, separated by commas.
    #[arg(long, value_delimiter = ',', default_value = "email")]
    pub scopes: Vec<String>,
    /// Settings of the PostgreSQL pool.
    #[command(flatten)]
    pub database: DatabaseArgs,
}

impl std::fmt::Debug for RegisterOauthClientArgs {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RegisterOauthClientArgs")
            .field("app_env", &self.app_env)
            .field("client_id", &self.client_id)
            .field("name", &self.name)
            .field("scopes", &self.scopes)
            .finish_non_exhaustive()
    }
}

/// Why the client of the call is not registered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// The identifier is missing or malformed.
    #[error("REGISTER_CLIENT_ID must be 1 to 32 letters, digits, `-`, `_` or `.`")]
    Identifier,
    /// The secret is missing or too short.
    #[error("REGISTER_CLIENT_SECRET must have at least {MIN_SECRET_LENGTH} characters")]
    Secret,
    /// The name is empty.
    #[error("--name must not be empty")]
    Name,
    /// A scope is not one that the server knows.
    #[error("--scopes must list known scopes")]
    Scopes,
}

/// The identifier belongs to a client with another name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a client with this identifier and another name exists; it was not changed")]
pub struct OtherClient;

/// The client that the arguments describe.
///
/// # Errors
///
/// [`Refused`] names the first argument that is not usable, and never its value.
pub fn requested(
    args: &RegisterOauthClientArgs,
    hasher: &dyn ClientSecretHasher,
) -> Result<Client, Refused> {
    let id = ClientId::parse(args.client_id.as_deref().unwrap_or_default())
        .map_err(|_malformed| Refused::Identifier)?;
    let secret = args
        .client_secret
        .as_deref()
        .filter(|secret| secret.len() >= MIN_SECRET_LENGTH)
        .ok_or(Refused::Secret)?;
    if args.name.trim().is_empty() {
        return Err(Refused::Name);
    }
    let scopes = args
        .scopes
        .iter()
        .map(|scope| Scope::parse(scope).map_err(|_unknown| Refused::Scopes))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(
        Client::new(id, args.name.clone(), Some(hasher.hash(secret)))
            .with_grants(vec![Grant::ClientCredentials])
            .with_scopes(scopes),
    )
}

/// Stores the client and returns its identifier.
async fn register(
    clients: &dyn ClientRepository,
    mut client: Client,
) -> Result<ClientId, BoxError> {
    if let Some(known) = clients.find(&client.id).await? {
        if known.name != client.name {
            return Err(OtherClient.into());
        }
        client.active = known.active;
    }
    clients.save(&client).await?;
    Ok(client.id)
}

fn execute(settings: &PostgresSettings, client: Client) -> Result<ClientId, BoxError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _entered = runtime.enter();
    let clients = PgClientRepository::new(connect_lazy_as(settings, "register-oauth-client")?);
    runtime.block_on(register(&clients, client))
}

/// Registers the client and prints `registered OAuth client <id>`.
///
/// The status is 0 on success, 1 when the database fails or the identifier belongs to another
/// client, and 2 for an unusable argument or an invalid configuration.
pub fn run(
    args: &RegisterOauthClientArgs,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    let client = match requested(args, &Sha256ClientSecrets::new()) {
        Ok(client) => client,
        Err(refused) => {
            let _written = writeln!(stderr, "error: {refused}");
            return ExitCode::from(REJECTED);
        }
    };
    let settings = match database_settings_in(args.app_env.as_deref(), &args.database) {
        Ok(settings) => settings,
        Err(errors) => return serve::reject(&errors),
    };
    finish(execute(&settings, client), stdout, stderr)
}

/// Prints the identifier of the client, or the failure.
fn finish(
    outcome: Result<ClientId, BoxError>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    match outcome {
        Ok(id) => writeln!(stdout, "registered OAuth client {id}").map_or_else(
            |error| command::failure(&error, stderr),
            |()| ExitCode::SUCCESS,
        ),
        Err(error) => command::failure(&*error, stderr),
    }
}

#[cfg(test)]
mod tests;
