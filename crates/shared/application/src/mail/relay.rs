//! The relay loop: claims one pending delivery at a time, checks that its token is still current,
//! sends it and records the outcome against the fencing token of the claim.

use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::mail::{
    Claim, CurrencyCheck, CurrencyError, DeliveryFailure, FailureReason, LeaseTerms,
    MailDeliveryStore, MailRenderer, MailStoreError, MailTransport, RenderError, RenderedMail,
};
use shared_domain::port::messaging::Heartbeat;

/// The collaborators of the relay.
#[derive(Debug, Clone)]
pub struct MailRelayPorts {
    /// The `mail_deliveries` rows.
    pub store: Arc<dyn MailDeliveryStore>,
    /// The check that a token is still the current one.
    pub currency: Arc<dyn CurrencyCheck>,
    /// Turns an intent into a mail.
    pub renderer: Arc<dyn MailRenderer>,
    /// The SMTP relay.
    pub transport: Arc<dyn MailTransport>,
    /// The liveness mark, beaten once per round.
    pub heartbeat: Arc<dyn Heartbeat>,
}

/// How the relay paces itself and retries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MailRelaySettings {
    /// The lease of a claim and the attempts a delivery may use.
    pub terms: LeaseTerms,
    /// How long to wait when no delivery is due.
    pub idle: Duration,
    /// The wait after the first temporary failure; every further one doubles it.
    pub retry_base: Duration,
    /// The longest wait between two attempts.
    pub retry_cap: Duration,
    /// How many temporary refusals of the recipient end the delivery.
    pub rcpt_limit: u32,
}

impl Default for MailRelaySettings {
    fn default() -> Self {
        Self {
            terms: LeaseTerms {
                lease: Duration::from_secs(60),
                max_attempts: 5,
            },
            idle: Duration::from_secs(5),
            retry_base: Duration::from_secs(30),
            retry_cap: Duration::from_secs(3600),
            rcpt_limit: 3,
        }
    }
}

/// What one round did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing was due.
    Idle,
    /// The mail was sent.
    Sent,
    /// The token was no longer current: nothing was sent.
    Skipped,
    /// The delivery ended `failed`.
    Failed(FailureReason),
    /// The delivery waits for another attempt.
    Retry,
    /// Another worker holds the delivery now: this one left it alone.
    Superseded,
}

/// Sends the pending mails.
#[derive(Debug)]
pub struct MailRelay {
    ports: MailRelayPorts,
    settings: MailRelaySettings,
}

impl MailRelay {
    /// A relay over `ports`, paced by `settings`.
    #[must_use]
    pub const fn new(ports: MailRelayPorts, settings: MailRelaySettings) -> Self {
        Self { ports, settings }
    }

    /// One round: beats, claims the oldest due delivery and settles it. A failure of the store
    /// is logged and the round counts as idle.
    pub async fn run_once(&self) -> Outcome {
        self.ports.heartbeat.beat();
        match self.ports.store.claim(self.settings.terms).await {
            Ok(Some(claim)) => self.settle(&claim).await.unwrap_or_else(store_failed),
            Ok(None) => Outcome::Idle,
            Err(error) => store_failed(error),
        }
    }

    async fn settle(&self, claim: &Claim) -> Result<Outcome, MailStoreError> {
        match self.currency(claim).await {
            Currency::Current => self.deliver_if_held(claim).await,
            Currency::Stale => self.skip(claim).await,
            Currency::Unknown => self.retry(claim, false).await,
        }
    }

    async fn currency(&self, claim: &Claim) -> Currency {
        let Some(token) = &claim.intent.token else {
            return Currency::Current;
        };
        match self.ports.currency.is_current(token).await {
            Ok(true) => Currency::Current,
            Ok(false) => Currency::Stale,
            Err(error) => {
                log_currency_failure(error);
                Currency::Unknown
            }
        }
    }

    /// Renews the lease, which fences out a worker that stalled; only the holder sends.
    async fn deliver_if_held(&self, claim: &Claim) -> Result<Outcome, MailStoreError> {
        let held = self
            .ports
            .store
            .renew(claim, self.settings.terms.lease)
            .await?;
        if held {
            self.deliver(claim).await
        } else {
            Ok(Outcome::Superseded)
        }
    }

    async fn skip(&self, claim: &Claim) -> Result<Outcome, MailStoreError> {
        let recorded = self.ports.store.mark_skipped(claim).await?;
        Ok(settled(recorded, Outcome::Skipped))
    }

    async fn deliver(&self, claim: &Claim) -> Result<Outcome, MailStoreError> {
        match self.ports.renderer.render(&claim.intent, &claim.message_id) {
            Ok(mail) => self.send(claim, &mail).await,
            Err(error) => {
                log_render_failure(&error);
                self.fail(claim, FailureReason::MessageRejected).await
            }
        }
    }

    async fn send(&self, claim: &Claim, mail: &RenderedMail) -> Result<Outcome, MailStoreError> {
        match self.ports.transport.send(mail).await {
            Ok(()) => {
                let recorded = self.ports.store.mark_sent(claim).await?;
                Ok(settled(recorded, Outcome::Sent))
            }
            Err(DeliveryFailure::PermanentRejection) => {
                self.fail(claim, FailureReason::PermanentRejection).await
            }
            Err(DeliveryFailure::MessageRejected) => {
                self.fail(claim, FailureReason::MessageRejected).await
            }
            Err(DeliveryFailure::Transient { rcpt_stage }) => self.retry(claim, rcpt_stage).await,
        }
    }

    async fn fail(&self, claim: &Claim, reason: FailureReason) -> Result<Outcome, MailStoreError> {
        let recorded = self.ports.store.mark_failed(claim, reason).await?;
        Ok(settled(recorded, Outcome::Failed(reason)))
    }

    /// Puts the delivery back, or fails it when it used its attempts or the recipient breaker is
    /// open.
    async fn retry(&self, claim: &Claim, rcpt_stage: bool) -> Result<Outcome, MailStoreError> {
        if claim.attempts >= self.settings.terms.max_attempts {
            return self.fail(claim, FailureReason::MaxAttempts).await;
        }
        let refusals = claim.rcpt_failures.saturating_add(u32::from(rcpt_stage));
        if rcpt_stage && refusals >= self.settings.rcpt_limit {
            return self.fail(claim, FailureReason::RcptBreakerExhausted).await;
        }
        let delay = self.backoff(claim.attempts);
        let recorded = self.ports.store.release(claim, delay, rcpt_stage).await?;
        Ok(settled(recorded, Outcome::Retry))
    }

    /// The wait after the `attempts`-th attempt: the base, doubled for each earlier one, capped.
    fn backoff(&self, attempts: u32) -> Duration {
        let doublings = attempts.saturating_sub(1).min(16);
        self.settings
            .retry_base
            .saturating_mul(2_u32.saturating_pow(doublings))
            .min(self.settings.retry_cap)
    }

    /// Relays until `stop` completes. After a delivery the next round starts at once; after an
    /// idle round the relay waits `idle` first.
    pub async fn run<S: Future<Output = ()>>(&self, stop: S) {
        let mut stop = std::pin::pin!(stop);
        loop {
            let outcome = self.run_once().await;
            let pause = if outcome == Outcome::Idle {
                self.settings.idle
            } else {
                Duration::ZERO
            };
            tokio::select! {
                biased;
                () = &mut stop => return,
                () = tokio::time::sleep(pause) => {}
            }
        }
    }
}

/// What is known about the token of a delivery.
#[derive(Debug, Clone, Copy)]
enum Currency {
    /// The mail has no token, or its token is the current one.
    Current,
    /// The token was replaced or used: the mail must not be sent.
    Stale,
    /// The check failed: the delivery is tried again later.
    Unknown,
}

fn log_currency_failure(error: CurrencyError) {
    tracing::warn!(%error, "the currency of a mail token could not be decided");
}

fn log_render_failure(error: &RenderError) {
    tracing::error!(%error, "a mail could not be rendered");
}

/// `outcome` when the outcome was recorded, `Superseded` when the fence rejected the write.
const fn settled(recorded: bool, outcome: Outcome) -> Outcome {
    if recorded {
        outcome
    } else {
        Outcome::Superseded
    }
}

fn store_failed(error: MailStoreError) -> Outcome {
    tracing::warn!(%error, "the mail relay could not use the delivery store");
    Outcome::Idle
}

#[cfg(test)]
mod tests;
