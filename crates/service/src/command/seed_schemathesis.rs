//! `service seed-schemathesis`: creates the three accounts that the Schemathesis run acts on.
//!
//! It exists only in a binary built with the `test-fixtures` feature and refuses to run unless
//! `APP_ENV` is `schemathesis` or `test`, so production can neither contain nor run it (FR-36).
//!
//! The command stores a confirmed *actor*, whose address and password the hooks of
//! `tests/schemathesis/` use to sign in, and a confirmed *target* with a well-known identifier, which
//! the operations with a `{id}` path parameter act on. A third confirmed account, the *two-factor* account, has two-factor
//! authentication enabled with the well-known secret [`TWO_FACTOR_SECRET`] (base32, SHA-1, six digits, 30 s steps), which the
//! command encrypts as the service does (AES-256-GCM under `TWO_FACTOR_ENCRYPTION_KEY`, the key identifier of the bootstrap),
//! so that the hooks can sign in with a TOTP code and reach the operations that need two-factor authentication and a recent
//! sign-in (`POST /api/2fa/recovery-codes`). The account stores no recovery code. Running the command again replaces the
//! accounts.
//!
//! The fixture hash intentionally uses the compiled Argon2 defaults, not the `PASSWORD_HASH_*` configuration: a
//! configuration that is not the default only rehashes the password at the first sign-in.

use std::io::Write;
use std::process::ExitCode;

use clap::Args;
use shared_domain::{BoxError, Uuid};
use shared_infrastructure::persistence::{PostgresSettings, connect_lazy};
use user_domain::credential::SecretCipher as _;
use user_domain::user::{Initials, User, UserRecord, UserRepository};
use user_infrastructure::crypto::{AesGcmSecretCipher, Argon2PasswordHasher};
use user_infrastructure::persistence::PgUserRepository;

use crate::bootstrap::two_factor::KEY_ID;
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

/// The identifier of the account with two-factor authentication.
pub const TWO_FACTOR_ID: &str = "0190f3a0-0000-7000-8000-000000000003";

/// The address of the account with two-factor authentication.
pub const TWO_FACTOR_EMAIL: &str = "schemathesis.twofactor@example.com";

/// The TOTP secret of the account with two-factor authentication, in base32 (20 bytes).
///
/// A fixture that opens nothing outside a test environment: the hooks of `tests/schemathesis/` compute the codes from it.
pub const TWO_FACTOR_SECRET: &str = "SCHEMATHESISTWOFACTORSECRET23456";

/// The password of the accounts: a fixture that opens nothing outside a test environment.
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
    /// The key that encrypts two-factor secrets, 32 bytes in base64: the one of the service under test.
    #[arg(
        long = "two-factor-encryption-key",
        env = "TWO_FACTOR_ENCRYPTION_KEY",
        hide_env_values = true
    )]
    pub two_factor_encryption_key: Option<String>,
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

/// The two-factor secret as the service stores it: encrypted under `key`.
///
/// # Errors
///
/// An error when the key is missing or is not 32 bytes in base64.
pub fn encrypted_secret(key: Option<&str>) -> Result<String, BoxError> {
    let key = key.ok_or("TWO_FACTOR_ENCRYPTION_KEY is not set")?;
    let cipher = AesGcmSecretCipher::new(KEY_ID, key)?;
    Ok(cipher.encrypt(TWO_FACTOR_SECRET)?)
}

/// The record of a confirmed account with the fixture password, stored as `hash`, and without two-factor authentication.
fn plain_record(id: &str, email: &str, initials: &str, hash: &str) -> Result<UserRecord, BoxError> {
    Ok(UserRecord {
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
    })
}

/// The confirmed account with two-factor authentication enabled and `secret` (already encrypted) stored.
fn two_factor_account(hash: &str, secret: &str) -> Result<User, BoxError> {
    Ok(User::restore(UserRecord {
        two_factor_enabled: true,
        two_factor_secret: Some(secret.to_owned()),
        ..plain_record(TWO_FACTOR_ID, TWO_FACTOR_EMAIL, "SF", hash)?
    }))
}

/// A confirmed account without two-factor authentication.
fn account(id: &str, email: &str, initials: &str, hash: &str) -> Result<User, BoxError> {
    Ok(User::restore(plain_record(id, email, initials, hash)?))
}

/// The accounts that the command stores: the actor, the target and the account with two-factor authentication, whose
/// secret is stored as `encrypted_secret`.
///
/// # Errors
///
/// An error when a fixture constant is not accepted by the model, which a test rules out.
pub fn fixture_users(hash: &str, encrypted_secret: &str) -> Result<[User; 3], BoxError> {
    Ok([
        account(ACTOR_ID, ACTOR_EMAIL, "SA", hash)?,
        account(TARGET_ID, TARGET_EMAIL, "ST", hash)?,
        two_factor_account(hash, encrypted_secret)?,
    ])
}

/// Stores the accounts, or replaces them.
async fn seed(users: &dyn UserRepository, hash: &str, secret: &str) -> Result<(), BoxError> {
    for user in fixture_users(hash, secret)? {
        users.save(&user).await?;
    }
    Ok(())
}

fn execute(settings: &PostgresSettings, key: Option<&str>) -> Result<(), BoxError> {
    let secret = encrypted_secret(key)?;
    let hash = Argon2PasswordHasher::new().hash_now(PASSWORD)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _entered = runtime.enter();
    let users = PgUserRepository::new(connect_lazy(settings)?);
    runtime.block_on(seed(&users, &hash, &secret))
}

/// Creates the accounts and prints `seeded Schemathesis accounts <actor id> <target id> <two-factor id>`.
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
    report(
        execute(&settings, args.two_factor_encryption_key.as_deref()),
        stdout,
        stderr,
    )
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
            "seeded Schemathesis accounts {ACTOR_ID} {TARGET_ID} {TWO_FACTOR_ID}"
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
