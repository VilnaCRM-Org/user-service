//! The wiring of the update of a profile (story 8.1), of the confirmation and cancellation of an
//! e-mail change (story 8.2) and of the first password of a social-only account (story 8.3).

use std::sync::Arc;

use shared_infrastructure::bus::{InMemoryCommandBus, InMemoryQueryBus};
use shared_infrastructure::telemetry::PrometheusMetrics;
use user_application::command::cancel_email_change::{CancelEmailChange, CancelEmailChangeHandler};
use user_application::command::confirm_email_change::{
    ConfirmEmailChange, ConfirmEmailChangeHandler,
};
use user_application::command::email_change::settle::{EmailChangeSettler, SettlePorts};
use user_application::command::set_password::{SetPassword, SetPasswordHandler, SetPasswordPorts};
use user_application::command::update_user::{UpdateUser, UpdateUserHandler, UpdateUserPorts};
use user_application::query::email_change_owner::{EmailChangeOwner, EmailChangeOwnerHandler};
use user_application::query::email_taken_by_other::{EmailTakenByOther, EmailTakenByOtherHandler};
use user_application::step_up::{StepUp, StepUpPorts};
use user_domain::user::UserRepository;
use user_infrastructure::crypto::{RandomTokenGenerator, Sha256TokenHash};

use super::two_factor::code_services;
use super::{Adapters, BootstrapError, email_change_limiter};
use crate::config::Config;

/// The step-up checks of the sensitive changes: the session of the caller and the second-factor
/// code, with the services of the two-factor handlers.
pub(super) fn step_up(adapters: &Adapters) -> StepUp {
    let (checker, _issuer) = code_services(adapters);
    StepUp::new(StepUpPorts {
        sessions: Arc::clone(&adapters.sign_in.sessions),
        checker,
        clock: Arc::clone(&adapters.clock),
    })
}

/// The handler of the first password, over the adapters.
fn set_password_handler(adapters: &Adapters, config: &Config) -> SetPasswordHandler {
    SetPasswordHandler::new(SetPasswordPorts {
        users: Arc::clone(&adapters.users),
        hasher: Arc::clone(&adapters.hasher),
        step_up: step_up(adapters),
        store: Arc::clone(&adapters.two_factor.profile),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
        audit: Arc::clone(&adapters.audit),
        events_topic: config.kafka.events_topic.clone(),
    })
}

/// The handler of the update, over the adapters: the step-up of an address change checks the
/// session of the caller and the second-factor code with the services of the two-factor handlers.
///
/// # Errors
///
/// [`BootstrapError::RateLimit`] when a limiter of the address changes has no limit.
fn update_user_handler(
    adapters: &Adapters,
    config: &Config,
) -> Result<UpdateUserHandler, BootstrapError> {
    let email_changes = email_change_limiter::limiter(
        adapters.rate_limits.as_ref(),
        &config.rate_limits,
        &adapters.clock,
        Arc::<PrometheusMetrics>::clone(&adapters.metrics),
    )?;
    Ok(UpdateUserHandler::new(UpdateUserPorts {
        email_changes,
        users: Arc::clone(&adapters.users),
        hasher: Arc::clone(&adapters.hasher),
        step_up: step_up(adapters),
        store: Arc::clone(&adapters.two_factor.profile),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
        audit: Arc::clone(&adapters.audit),
        lockout: Arc::clone(&adapters.sign_in.lockout),
        metrics: Arc::<PrometheusMetrics>::clone(&adapters.metrics),
        events_topic: config.kafka.events_topic.clone(),
        tokens: Arc::new(RandomTokenGenerator::new()),
        token_hash: Arc::new(Sha256TokenHash::new()),
        frontend_base_url: config.app.frontend_base_url.clone(),
    }))
}

/// The settlement of the tokens of an e-mail change, which the confirmation and the cancellation
/// share.
fn settler(adapters: &Adapters, config: &Config) -> EmailChangeSettler {
    EmailChangeSettler::new(SettlePorts {
        store: Arc::clone(&adapters.two_factor.email_changes),
        token_hash: Arc::new(Sha256TokenHash::new()),
        clock: Arc::clone(&adapters.clock),
        ids: Arc::clone(&adapters.uuid_generator),
        audit: Arc::clone(&adapters.audit),
        events_topic: config.kafka.events_topic.clone(),
    })
}

/// Registers the update of a profile (story 8.1), the confirmation and the cancellation of an
/// e-mail change (story 8.2) and the first password (story 8.3).
///
/// # Errors
///
/// [`BootstrapError::DuplicateHandler`] when the command has two handlers, and
/// [`BootstrapError::RateLimit`] when a limiter of the address changes has no limit.
pub(super) fn register_commands(
    bus: InMemoryCommandBus,
    adapters: &Adapters,
    config: &Config,
) -> Result<InMemoryCommandBus, BootstrapError> {
    Ok(bus
        .register::<UpdateUser, _>(update_user_handler(adapters, config)?)?
        .register::<SetPassword, _>(set_password_handler(adapters, config))?
        .register::<ConfirmEmailChange, _>(ConfirmEmailChangeHandler::new(settler(
            adapters, config,
        )))?
        .register::<CancelEmailChange, _>(CancelEmailChangeHandler::new(settler(
            adapters, config,
        )))?)
}

/// Registers the query that tells whether another account has an address (story 8.1) and the one
/// that finds the owner of an e-mail change token (story 8.2).
///
/// # Errors
///
/// [`BootstrapError::DuplicateHandler`] when the query has two handlers.
pub(super) fn register_queries(
    bus: InMemoryQueryBus,
    repository: &Arc<dyn UserRepository>,
    adapters: &Adapters,
) -> Result<InMemoryQueryBus, BootstrapError> {
    Ok(bus
        .register::<EmailTakenByOther, _>(EmailTakenByOtherHandler::new(Arc::clone(repository)))?
        .register::<EmailChangeOwner, _>(EmailChangeOwnerHandler::new(
            Arc::clone(&adapters.two_factor.email_changes),
            Arc::new(Sha256TokenHash::new()),
        ))?)
}
