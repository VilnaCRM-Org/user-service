//! `service mail-relay`: sends the pending `mail_deliveries` over SMTP until stopped.
//!
//! The relay claims one delivery at a time under a lease, checks that the token of the mail is
//! still current, and records the outcome against its fencing token. The frame around the loop
//! is the one of the other workers (logging, a runtime, SIGTERM and SIGINT), over the settings of
//! the mail group.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use shared_application::mail::{
    CurrencyRegistry, MailRelay, MailRelayPorts, MailRelaySettings as Pacing,
};
use shared_domain::port::mail::{CurrencyCheck, TokenKind};
use shared_domain::{BoxError, Clock};
use shared_infrastructure::clock::SystemClock;
use shared_infrastructure::heartbeat::FileHeartbeat;
use shared_infrastructure::i18n::CatalogueTranslator;
use shared_infrastructure::mail::{
    PayloadCipher, PgMailDeliveryStore, SmtpEncryption, SmtpSettings, SmtpTransport,
    TemplateRenderer,
};
use shared_infrastructure::persistence::connect_lazy_as;
use shared_infrastructure::telemetry::PrometheusMetrics;
use sqlx::PgPool;

use user_infrastructure::persistence::confirmation_tokens::PgConfirmationTokens;
use user_infrastructure::persistence::{PgEmailChangeTokens, PgPasswordResetTokens};

use crate::cli::MailRelayArgs;
use crate::command::serve::{self, Signals, log_signal};
use crate::command::worker::{self, Stop};
use crate::config::mail::MailSettings;
use crate::config::{MailWorkerSettings, mail_relay_concurrency_for};
use crate::telemetry;

/// How to reach the relay, from the mail group. The group validates `SMTP_ENCRYPTION`, so any
/// other value than the two secured ones is a plain connection.
fn smtp(mail: &MailSettings) -> SmtpSettings {
    SmtpSettings {
        host: mail.smtp_host.clone(),
        port: mail.smtp_port,
        username: mail.smtp_username.clone(),
        password: mail.smtp_password.expose().to_owned(),
        encryption: match mail.smtp_encryption.as_str() {
            "starttls" => SmtpEncryption::StartTls,
            "tls" => SmtpEncryption::Tls,
            _ => SmtpEncryption::None,
        },
        timeout: mail.smtp_timeout,
        sender: mail.sender.clone(),
    }
}

/// The pacing of the relay: the defaults, with the deliveries in flight lowered to what the pool
/// serves. A pool that cannot serve `MAIL_RELAY_CONCURRENCY` (the default 8 against a pool of 3)
/// would make the deliveries wait for a connection until `DATABASE_ACQUIRE_TIMEOUT` and be tried
/// again after the retry delay, so the relay runs fewer and says so.
fn pacing(settings: &MailWorkerSettings) -> Pacing {
    Pacing {
        concurrency: served_concurrency(settings),
        ..Pacing::default()
    }
}

/// The concurrency that the pool serves; a warning names it and the configured one when they differ.
fn served_concurrency(settings: &MailWorkerSettings) -> usize {
    let max_connections = settings.database.max_connections;
    let served = mail_relay_concurrency_for(settings.concurrency, max_connections);
    if served < settings.concurrency {
        log_lowered(settings.concurrency, served, max_connections);
    }
    served
}

const LOWERED: &str =
    "MAIL_RELAY_CONCURRENCY is above what DATABASE_MAX_CONNECTIONS serves, the relay sends fewer";

fn log_lowered(configured: usize, effective: usize, max_connections: u32) {
    tracing::warn!(configured, effective, max_connections, "{LOWERED}");
}

/// The relay of the settings, over the real adapters. Nothing is contacted before the first round.
///
/// The registry holds the currency checks of the confirmation, password-reset and e-mail-change
/// tokens, and a mail whose kind has none waits unsent.
fn relay(settings: &MailWorkerSettings, pool: PgPool) -> Result<MailRelay, BoxError> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let cipher = Arc::new(PayloadCipher::new(
        settings.mail.payload_encryption_key.expose(),
    ));
    let translator = Arc::new(CatalogueTranslator::embedded()?);
    let email_changes: Arc<dyn CurrencyCheck> =
        Arc::new(PgEmailChangeTokens::new(pool.clone(), Arc::clone(&clock)));
    let currency = CurrencyRegistry::new()
        .with(
            TokenKind::Confirmation,
            Arc::new(PgConfirmationTokens::new(pool.clone(), Arc::clone(&clock))),
        )
        .with(
            TokenKind::PasswordReset,
            Arc::new(PgPasswordResetTokens::new(pool.clone(), Arc::clone(&clock))),
        )
        .with(TokenKind::EmailChangeConfirm, Arc::clone(&email_changes))
        .with(TokenKind::EmailChangeCancel, email_changes);
    Ok(MailRelay::new(
        MailRelayPorts {
            store: Arc::new(PgMailDeliveryStore::new(pool, Arc::clone(&clock), cipher)),
            currency: Arc::new(currency),
            renderer: Arc::new(TemplateRenderer::new(translator)?),
            transport: Arc::new(SmtpTransport::new(
                &smtp(&settings.mail),
                Arc::clone(&clock),
            )?),
            heartbeat: Arc::new(FileHeartbeat::new(
                PathBuf::from(&settings.heartbeat_file),
                clock,
            )),
        },
        pacing(settings),
    ))
}

async fn execute(
    settings: &MailWorkerSettings,
    stop: Stop,
    metrics: &Arc<PrometheusMetrics>,
) -> Result<(), BoxError> {
    let pool = connect_lazy_as(&settings.database, "mail-relay")?;
    let relay = relay(settings, pool.clone())?;
    let sampling = worker::sample_pool(metrics, &pool);
    relay.run(stop).await;
    sampling.abort();
    Ok(())
}

async fn frame(settings: &MailWorkerSettings) -> Result<(), BoxError> {
    let signals = Signals::install()?;
    let stop: Stop = Box::pin(async move { log_signal(signals.received().await) });
    let metrics = Arc::new(PrometheusMetrics::new());
    worker::with_metrics(
        settings.management,
        Arc::clone(&metrics),
        execute(settings, stop, &metrics),
    )
    .await
}

fn start(settings: &MailWorkerSettings) -> Result<(), BoxError> {
    telemetry::init(&settings.log_level, std::io::stdout)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let outcome = runtime.block_on(frame(settings));
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    outcome
}

/// Sends mails until SIGTERM or SIGINT: 0 on a clean stop, 1 on a failure, 2 for an invalid
/// configuration.
pub fn run(args: &MailRelayArgs) -> ExitCode {
    match MailWorkerSettings::from_args(args) {
        Ok(settings) => finish(start(&settings)),
        Err(errors) => serve::reject(&errors),
    }
}

fn finish(outcome: Result<(), BoxError>) -> ExitCode {
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => log_failed(&error),
    }
}

fn log_failed(error: &BoxError) -> ExitCode {
    tracing::error!(command = "mail-relay", error = %error, "worker failed");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests;
