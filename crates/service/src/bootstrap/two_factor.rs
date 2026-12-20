//! The wiring of the two-factor use cases: the stores, the cipher of the secrets and the four
//! handlers.

use std::sync::Arc;

use shared_domain::port::kv::KeyValueStore;
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::persistence::connect_lazy;
use sqlx::PgPool;
use user_application::command::confirm_two_factor::{ConfirmPorts, ConfirmTwoFactorHandler};
use user_application::command::disable_two_factor::{DisablePorts, DisableTwoFactorHandler};
use user_application::command::regenerate_recovery_codes::{
    RegeneratePorts, RegenerateRecoveryCodesHandler,
};
use user_application::command::setup_two_factor::{SetupPorts, SetupTwoFactorHandler};
use user_application::command::two_factor::{CheckerPorts, CodeChecker, RecoveryCodeIssuer};
use user_application::http::two_factor::TwoFactorState;
use user_domain::credential::{CipherError, RecoveryCodeHasher, SecretCipher};
use user_domain::email_change::EmailChangeStore;
use user_domain::profile::ProfileStore;
use user_domain::two_factor::{TwoFactorEnrollment, TwoFactorStore};
use user_infrastructure::cache::CachedUserRepository;
use user_infrastructure::crypto::{AesGcmSecretCipher, Argon2RecoveryCodeHasher};
use user_infrastructure::persistence::users::PgUserRepository;
use user_infrastructure::persistence::{
    PgEmailChangeRequests, PgProfileStore, PgTwoFactorEnrollment, PgTwoFactorStore,
};
use user_infrastructure::totp::{RandomRecoveryCodeGenerator, RandomTotpGenerator, TotpRsVerifier};

use super::{Adapters, BootstrapError, mail_outbox};
use crate::config::{AppEnv, Config};
use crate::oauth_revocation::account_revocation;

/// The identifier of the key that encrypts the secrets. The payloads of the PHP service have no
/// identifier; they are migrated by re-encrypting them under this one.
const KEY_ID: &str = "v1";

/// The driven ports of the two-factor use cases.
#[derive(Debug, Clone)]
pub struct TwoFactorPorts {
    /// The recovery codes and the replay guard of the time step.
    pub store: Arc<dyn TwoFactorStore>,
    /// Turns two-factor authentication on and off in one transaction.
    pub enrollment: Arc<dyn TwoFactorEnrollment>,
    /// Encrypts and decrypts the secrets.
    pub cipher: Arc<dyn SecretCipher>,
    /// Stores a change of the profile; it drops the cache entry as the enrollment does, so it is
    /// built from the same repository (story 8.1).
    pub profile: Arc<dyn ProfileStore>,
    /// Settles the tokens of an e-mail change; built from the same repository as `profile`
    /// (story 8.2).
    pub email_changes: Arc<dyn EmailChangeStore>,
}

/// The cipher of a service whose key is not usable: every use fails, so that a setup answers 500
/// and no secret is ever stored in the clear.
#[derive(Debug, Clone, Copy)]
struct UnusableCipher(CipherError);

impl SecretCipher for UnusableCipher {
    fn encrypt(&self, _plaintext: &str) -> Result<String, CipherError> {
        Err(self.0)
    }

    fn decrypt(&self, _payload: &str) -> Result<String, CipherError> {
        Err(self.0)
    }
}

/// The cipher of the configured key. A key that is not 32 bytes in base64 stops a production
/// service; elsewhere it leaves the service running with a cipher that fails, as the development
/// default is an empty key.
///
/// # Errors
///
/// [`BootstrapError::TwoFactorKey`] in production for an unusable key.
fn secret_cipher(config: &Config) -> Result<Arc<dyn SecretCipher>, BootstrapError> {
    match AesGcmSecretCipher::new(KEY_ID, config.auth.two_factor_encryption_key.expose()) {
        Ok(cipher) => Ok(Arc::new(cipher)),
        Err(error) => unusable(config, error),
    }
}

const UNUSABLE_KEY: &str =
    "TWO_FACTOR_ENCRYPTION_KEY is not a base64 key of 32 bytes: two-factor setup is unavailable";

/// What a key that cannot be used leads to: the end of a production start, a cipher that fails
/// anywhere else.
fn unusable(config: &Config, error: CipherError) -> Result<Arc<dyn SecretCipher>, BootstrapError> {
    if config.app_env == AppEnv::Prod {
        return Err(BootstrapError::TwoFactorKey(error));
    }
    tracing::warn!(%error, "{UNUSABLE_KEY}");
    Ok(Arc::new(UnusableCipher(error)))
}

impl TwoFactorPorts {
    /// The ports over `pool`; `users` is the cached repository whose entry a change drops.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::TwoFactorKey`] in production for an unusable key.
    pub fn new(
        pool: PgPool,
        users: CachedUserRepository,
        config: &Config,
    ) -> Result<Self, BootstrapError> {
        Ok(Self {
            store: Arc::new(PgTwoFactorStore::new(pool.clone())),
            enrollment: Arc::new(PgTwoFactorEnrollment::new(pool.clone(), users.clone())),
            profile: Arc::new(
                PgProfileStore::new(
                    pool.clone(),
                    users.clone(),
                    mail_outbox(config),
                    Arc::new(SystemClock),
                )
                .with_credentials_revocation(account_revocation()),
            ),
            email_changes: Arc::new(
                PgEmailChangeRequests::new(pool, mail_outbox(config), users)
                    .with_credentials_revocation(account_revocation()),
            ),
            cipher: secret_cipher(config)?,
        })
    }

    /// The ports over a pool that connects on first use and a cache in `store`, for a test that
    /// never changes two-factor authentication.
    ///
    /// # Errors
    ///
    /// [`BootstrapError::Database`] when the database settings are unusable and
    /// [`BootstrapError::TwoFactorKey`] in production for an unusable key.
    pub fn unconnected(
        config: &Config,
        store: Arc<dyn KeyValueStore>,
    ) -> Result<Self, BootstrapError> {
        let pool = connect_lazy(&config.database)?;
        let users = CachedUserRepository::new(Arc::new(PgUserRepository::new(pool.clone())), store);
        Self::new(pool, users, config)
    }
}

/// The check of the codes and the issuer of the recovery codes, which three handlers share.
pub(super) fn code_services(adapters: &Adapters) -> (CodeChecker, RecoveryCodeIssuer) {
    let ports = &adapters.two_factor;
    let hasher: Arc<dyn RecoveryCodeHasher> = Arc::new(Argon2RecoveryCodeHasher::new());
    let issuer = RecoveryCodeIssuer::new(
        Arc::new(RandomRecoveryCodeGenerator),
        Arc::clone(&hasher),
        Arc::clone(&adapters.uuid_generator),
    );
    let checker = CodeChecker::new(CheckerPorts {
        totp: Arc::new(TotpRsVerifier),
        cipher: Arc::clone(&ports.cipher),
        store: Arc::clone(&ports.store),
        hasher,
        clock: Arc::clone(&adapters.clock),
    });
    (checker, issuer)
}

/// The state of the two-factor routes and mutations.
#[must_use]
pub(super) fn state(adapters: &Adapters, config: &Config) -> TwoFactorState {
    let ports = &adapters.two_factor;
    let (checker, issuer) = code_services(adapters);
    let topic = config.kafka.events_topic.clone();
    TwoFactorState {
        setup: Arc::new(SetupTwoFactorHandler::new(SetupPorts {
            users: Arc::clone(&adapters.users),
            totp: Arc::new(RandomTotpGenerator),
            cipher: Arc::clone(&ports.cipher),
        })),
        confirm: Arc::new(ConfirmTwoFactorHandler::new(
            ConfirmPorts {
                users: Arc::clone(&adapters.users),
                checker: checker.clone(),
                issuer: issuer.clone(),
                enrollment: Arc::clone(&ports.enrollment),
                clock: Arc::clone(&adapters.clock),
                ids: Arc::clone(&adapters.uuid_generator),
                audit: Arc::clone(&adapters.audit),
            },
            topic.clone(),
        )),
        disable: Arc::new(DisableTwoFactorHandler::new(
            DisablePorts {
                users: Arc::clone(&adapters.users),
                checker,
                enrollment: Arc::clone(&ports.enrollment),
                clock: Arc::clone(&adapters.clock),
                ids: Arc::clone(&adapters.uuid_generator),
                audit: Arc::clone(&adapters.audit),
            },
            topic,
        )),
        regenerate: Arc::new(RegenerateRecoveryCodesHandler::new(RegeneratePorts {
            users: Arc::clone(&adapters.users),
            sessions: Arc::clone(&adapters.sign_in.sessions),
            store: Arc::clone(&ports.store),
            issuer,
            clock: Arc::clone(&adapters.clock),
        })),
    }
}

#[cfg(test)]
mod tests;
