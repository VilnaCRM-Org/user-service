//! The relay loop: claims pending deliveries one after the other and settles several at once.
//!
//! Each delivery checks that its token is still current, sends its mail and records the outcome
//! against the fencing token of its claim; [`MailRelaySettings::concurrency`] bounds how many are
//! in flight.

use std::pin::{Pin, pin};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt as _;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use tokio::time::{Sleep, sleep};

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
    /// How many deliveries are settled at once. Sending is network I/O, so one relay that settles
    /// one mail at a time is bounded by the round trips of that mail (a connection, the exchange
    /// and four statements), not by the relay or the SMTP server. Every claim holds its own lease,
    /// so the deliveries of one relay do not touch each other. A value of 0 counts as 1.
    pub concurrency: usize,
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
            concurrency: 8,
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
        match self.claim_next().await {
            Some(claim) => self.settle_claim(&claim).await,
            None => Outcome::Idle,
        }
    }

    /// Beats and claims the oldest due delivery; a failure of the store is logged and counts as
    /// nothing due.
    async fn claim_next(&self) -> Option<Claim> {
        self.ports.heartbeat.beat();
        match self.ports.store.claim(self.settings.terms).await {
            Ok(claim) => claim,
            Err(error) => {
                log_store_failure(error);
                None
            }
        }
    }

    async fn settle_claim(&self, claim: &Claim) -> Outcome {
        self.settle(claim).await.unwrap_or_else(store_failed)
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

    /// Relays until `stop` completes. Claims are taken one after the other (each is one short
    /// statement, so no two claims race for a row) and up to `concurrency` claimed deliveries are
    /// settled at once. After a claim the next one is taken at once; when nothing is due the relay
    /// waits `idle` before it asks again, and meanwhile keeps settling what it holds.
    ///
    /// A claim is never abandoned: once `stop` completes no further delivery is claimed, and the
    /// ones in flight are settled before the relay returns, so a mail that was sent is recorded.
    pub async fn run<S: Future<Output = ()>>(&self, stop: S) {
        let mut stop = pin!(stop);
        let mut flight = Flight::new(self.settings.idle);
        loop {
            if flight.may_claim(self.settings.concurrency) {
                self.claim_into(&mut flight).await;
            } else if flight.finished() {
                return;
            } else {
                flight.wait(stop.as_mut()).await;
            }
        }
    }

    /// Claims the next delivery into `flight`, or starts the idle wait when none is due.
    ///
    /// The deliveries in flight keep progressing while the claim runs: the claim is one statement
    /// on the database, which can take as long as the pool makes it wait, and a mail that was sent
    /// must not wait for it to be recorded.
    async fn claim_into<'a>(&'a self, flight: &mut Flight<'a>) {
        let claimed = {
            let mut claiming = pin!(self.claim_next());
            loop {
                tokio::select! {
                    claimed = &mut claiming => break claimed,
                    Some(_settled) = flight.working.next(), if !flight.working.is_empty() => {}
                }
            }
        };
        if let Some(claim) = claimed {
            flight
                .working
                .push(Box::pin(async move { self.settle_claim(&claim).await }));
        } else {
            flight.rest();
        }
    }
}

/// What a running relay holds: the deliveries it settles and the state of its pacing.
struct Flight<'a> {
    working: FuturesUnordered<BoxFuture<'a, Outcome>>,
    stopping: bool,
    nothing_due: bool,
    idle: Duration,
    recheck: Pin<Box<Sleep>>,
}

impl Flight<'_> {
    fn new(idle: Duration) -> Self {
        Self {
            working: FuturesUnordered::new(),
            stopping: false,
            nothing_due: false,
            idle,
            recheck: Box::pin(sleep(idle)),
        }
    }

    /// Whether the next claim is due: not stopping, something may be due and a place is free.
    fn may_claim(&self, concurrency: usize) -> bool {
        !self.stopping && !self.nothing_due && self.working.len() < concurrency.max(1)
    }

    /// Whether the relay was told to stop and has settled everything it held.
    fn finished(&self) -> bool {
        self.stopping && self.working.is_empty()
    }

    /// Nothing is due: no claim before `idle` has passed.
    fn rest(&mut self) {
        self.nothing_due = true;
        self.recheck = Box::pin(sleep(self.idle));
    }

    /// Waits for the stop, a settled delivery or the end of the idle wait, whichever is first.
    async fn wait<S: Future<Output = ()>>(&mut self, stop: Pin<&mut S>) {
        let mut stop = stop;
        tokio::select! {
            biased;
            () = &mut stop, if !self.stopping => self.stopping = true,
            Some(_settled) = self.working.next(), if !self.working.is_empty() => {}
            () = &mut self.recheck, if self.nothing_due => self.nothing_due = false,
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

fn log_store_failure(error: MailStoreError) {
    tracing::warn!(%error, "the mail relay could not use the delivery store");
}

fn store_failed(error: MailStoreError) -> Outcome {
    log_store_failure(error);
    Outcome::Idle
}

#[cfg(test)]
mod tests;
