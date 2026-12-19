//! `service seed-schemathesis`: creates the two accounts that the Schemathesis run acts on.
//!
//! It exists only in a binary built with the `test-fixtures` feature and refuses to run unless
//! `APP_ENV` is `schemathesis` or `test`, so production can neither contain nor run it (FR-36).
//!
//! The command stores a confirmed *actor*, whose address and password the hooks of
//! `tests/schemathesis/` use to sign in, and a confirmed *target* with a well-known identifier, which
//! the operations with a `{id}` path parameter act on. Running it again replaces both accounts.
//!
//! The fixture hash intentionally uses the compiled Argon2 defaults, not the `PASSWORD_HASH_*` configuration: a
//! configuration that is not the default only rehashes the password at the first sign-in.

use std::io::Write;
use std::process::ExitCode;

use clap::Args;
use shared_domain::{BoxError, Uuid};
use shared_infrastructure::persistence::{PostgresSettings, connect_lazy};
use user_domain::user::{Initials, User, UserRecord, UserRepository};
use user_infrastructure::crypto::Argon2PasswordHasher;
use user_infrastructure::persistence::PgUserRepository;

use crate::cli::DatabaseArgs;
use crate::command::{self, REJECTED, serve};
use crate::config::database_settings;

/// The identifier of the actor.
pub const ACTOR_ID: &str = "0190f3a0-0000-7000-8000-000000000001";

/// The address of the actor.
pub const ACTOR_EMAIL: &str = "schemathesis.actor@example.com";

/// The identifier of the target.
pub const TARGET_ID: &str = "0190f3a0-0000-7000-8000-000000000002";

/// The address of the target.
pub const TARGET_EMAIL: &str = "schemathesis.target@example.com";

/// The password of both accounts: a fixture that opens nothing outside a test environment.
pub const PASSWORD: &str = "Schemathesis1Pass";

/// The environments the command runs in.
const ALLOWED: [&str; 2] = ["schemathesis", "test"];

/// Arguments of `seed-schemathesis`.
#[derive(Debug, Clone, Default, Args)]
pub struct SeedSchemathesisArgs {
    /// The environment the command runs in: `schemathesis` or `test`; anything else (a missing
    /// value included) makes the command refuse.
    #[arg(long = "app-env", env = "APP_ENV", hide_env_values = true)]
    pub app_env: Option<String>,
    /// Settings of the PostgreSQL pool.
    #[command(flatten)]
    pub database: DatabaseArgs,
}

/// The command ran outside a Schemathesis or test environment.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`service seed-schemathesis` runs only with APP_ENV set to schemathesis or test (APP_ENV is {found})"
)]
pub struct Refused {
    /// The value of `APP_ENV`, or `unset`.
    pub found: String,
}

/// Accepts the environment of the command.
///
/// # Errors
///
/// [`Refused`] for any value but `schemathesis` and `test`, and when it is not set.
pub fn ensure_fixture_environment(app_env: Option<&str>) -> Result<(), Refused> {
    match app_env {
        Some(name) if ALLOWED.contains(&name) => Ok(()),
        other => Err(Refused {
            found: other.map_or_else(|| "unset".to_owned(), str::to_owned),
        }),
    }
}

/// A confirmed account with the fixture password, stored as `hash`.
fn account(id: &str, email: &str, initials: &str, hash: &str) -> Result<User, BoxError> {
    Ok(User::restore(UserRecord {
        id: Uuid::parse(id)?,
        email: email.to_owned(),
        initials: Initials::parse(initials)?.as_str().to_owned(),
        password_hash: hash.to_owned(),
        confirmed: true,
        two_factor_enabled: false,
        two_factor_secret: None,
        last_accepted_totp_timestep: None,
        has_password: Some(true),
        pending_email: None,
        avatar_key: None,
    }))
}

/// The accounts that the command stores: the actor and the target.
///
/// # Errors
///
/// An error when a fixture constant is not accepted by the model, which a test rules out.
pub fn fixture_users(hash: &str) -> Result<[User; 2], BoxError> {
    Ok([
        account(ACTOR_ID, ACTOR_EMAIL, "SA", hash)?,
        account(TARGET_ID, TARGET_EMAIL, "ST", hash)?,
    ])
}

/// Stores the accounts, or replaces them.
async fn seed(users: &dyn UserRepository, hash: &str) -> Result<(), BoxError> {
    for user in fixture_users(hash)? {
        users.save(&user).await?;
    }
    Ok(())
}

fn execute(settings: &PostgresSettings) -> Result<(), BoxError> {
    let hash = Argon2PasswordHasher::new().hash_now(PASSWORD)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _entered = runtime.enter();
    let users = PgUserRepository::new(connect_lazy(settings)?);
    runtime.block_on(seed(&users, &hash))
}

/// Creates the accounts and prints `seeded Schemathesis accounts <actor id> <target id>`.
///
/// The exit status is 0 on success, 1 when the database fails and 2 when the environment is not a
/// fixture environment or the configuration is invalid.
pub fn run(
    args: &SeedSchemathesisArgs,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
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

/// Prints the identifiers of the seeded accounts, or the failure.
fn report(
    outcome: Result<(), BoxError>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> ExitCode {
    match outcome {
        Ok(()) => writeln!(
            stdout,
            "seeded Schemathesis accounts {ACTOR_ID} {TARGET_ID}"
        )
        .map_or_else(
            |error| command::failure(&error, stderr),
            |()| ExitCode::SUCCESS,
        ),
        Err(error) => command::failure(&*error, stderr),
    }
}

#[cfg(test)]
mod tests;
