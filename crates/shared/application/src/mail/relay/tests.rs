use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rstest::rstest;
use shared_domain::i18n::Locale;
use shared_domain::port::mail::{
    Claim, CurrencyCheck, CurrencyError, DeliveryFailure, DeliveryKey, FailureReason, LeaseTerms,
    MailDeliveryStore, MailIntent, MailRenderer, MailStoreError, MailTemplate, MailTransport,
    RenderError, RenderedMail, TokenKind, TokenReference,
};
use shared_domain::port::messaging::Heartbeat;
use shared_domain::value_object::uuid::Uuid;
use test_support::log::LogRecorder;

use super::{MailRelay, MailRelayPorts, MailRelaySettings, Outcome};

#[derive(Debug, Default)]
struct Store {
    claims: Mutex<VecDeque<Result<Option<Claim>, MailStoreError>>>,
    calls: Mutex<Vec<String>>,
    /// The write (counting from 0) from which on another worker holds the row.
    fenced_from: Option<usize>,
    /// Every outcome write fails.
    broken: bool,
    /// How long a claim takes.
    claim_delay: Duration,
    /// The claims that ended and the deliveries recorded as sent, in the order they happened.
    order: Mutex<Vec<&'static str>>,
}

impl Store {
    fn with(claim: Claim) -> Self {
        Self {
            claims: Mutex::new(VecDeque::from([Ok(Some(claim))])),
            ..Self::default()
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn record(&self, call: String) -> Result<bool, MailStoreError> {
        let index = {
            let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
            let index = calls.len();
            calls.push(call);
            index
        };
        if self.broken {
            Err(MailStoreError)
        } else {
            Ok(self.fenced_from.is_none_or(|from| index < from))
        }
    }
}

#[async_trait::async_trait]
impl MailDeliveryStore for Store {
    async fn claim(&self, _terms: LeaseTerms) -> Result<Option<Claim>, MailStoreError> {
        tokio::time::sleep(self.claim_delay).await;
        self.order
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push("claimed");
        self.claims
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or(Ok(None))
    }

    async fn renew(&self, _claim: &Claim, _lease: Duration) -> Result<bool, MailStoreError> {
        self.record("renew".to_owned())
    }

    async fn mark_sent(&self, _claim: &Claim) -> Result<bool, MailStoreError> {
        self.order
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push("sent");
        self.record("sent".to_owned())
    }

    async fn mark_skipped(&self, _claim: &Claim) -> Result<bool, MailStoreError> {
        self.record("skipped".to_owned())
    }

    async fn mark_failed(
        &self,
        _claim: &Claim,
        reason: FailureReason,
    ) -> Result<bool, MailStoreError> {
        self.record(format!("failed:{}", reason.name()))
    }

    async fn release(
        &self,
        _claim: &Claim,
        delay: Duration,
        rcpt_stage: bool,
    ) -> Result<bool, MailStoreError> {
        self.record(format!("release:{}:{rcpt_stage}", delay.as_secs()))
    }
}

#[derive(Debug)]
struct Currency(Result<bool, CurrencyError>);

#[async_trait::async_trait]
impl CurrencyCheck for Currency {
    async fn is_current(&self, _token: &TokenReference) -> Result<bool, CurrencyError> {
        self.0
    }
}

#[derive(Debug)]
struct Renderer(bool);

impl MailRenderer for Renderer {
    fn render(&self, intent: &MailIntent, message_id: &str) -> Result<RenderedMail, RenderError> {
        if self.0 {
            Ok(RenderedMail {
                message_id: message_id.to_owned(),
                to: intent.recipient.clone(),
                subject: "subject".to_owned(),
                html: "<p>html</p>".to_owned(),
                text: "text".to_owned(),
            })
        } else {
            Err(RenderError {
                reason: "broken".to_owned(),
            })
        }
    }
}

#[derive(Debug)]
struct Transport {
    answer: Result<(), DeliveryFailure>,
    sent: Mutex<Vec<String>>,
    /// How long one send takes.
    delay: Duration,
    active: AtomicUsize,
    /// The most sends that were under way at once.
    peak: AtomicUsize,
}

impl Transport {
    fn answering(answer: Result<(), DeliveryFailure>) -> Self {
        Self {
            answer,
            sent: Mutex::default(),
            delay: Duration::ZERO,
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        }
    }
}

#[async_trait::async_trait]
impl MailTransport for Transport {
    async fn send(&self, mail: &RenderedMail) -> Result<(), DeliveryFailure> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(active, Ordering::SeqCst);
        tokio::time::sleep(self.delay).await;
        self.active.fetch_sub(1, Ordering::SeqCst);
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(mail.message_id.clone());
        self.answer
    }
}

#[derive(Debug, Default)]
struct Beats(AtomicUsize);

/// More beats than any test needs: a relay that beats this often is spinning without a pause.
const MOST_BEATS: usize = 1_000;

impl Heartbeat for Beats {
    fn beat(&self) {
        let beats = self.0.fetch_add(1, Ordering::Relaxed);
        assert!(beats < MOST_BEATS, "the relay spins without waiting");
    }
}

fn claim(attempts: u32, rcpt_failures: u32, token: bool) -> Claim {
    Claim {
        id: Uuid::from_uuid(uuid::Uuid::from_u128(1)),
        fence: 3,
        attempts,
        rcpt_failures,
        message_id: "abc@example.com".to_owned(),
        intent: MailIntent {
            key: DeliveryKey {
                event_id: Uuid::from_uuid(uuid::Uuid::from_u128(2)),
                event_type: "UserRegistered".to_owned(),
                subscriber: "confirmation".to_owned(),
                role: "primary".to_owned(),
            },
            recipient: "user@example.com".to_owned(),
            locale: Locale::En,
            template: MailTemplate::EmailConfirmation,
            subject_key: "email.confirm.subject".to_owned(),
            text_key: "email.confirm.text".to_owned(),
            variables: BTreeMap::new(),
            token: token.then(|| TokenReference {
                kind: TokenKind::Confirmation,
                hash: "00".repeat(32),
            }),
        },
    }
}

struct Rig {
    store: Arc<Store>,
    transport: Arc<Transport>,
    beats: Arc<Beats>,
    relay: MailRelay,
}

fn rig(
    store: Store,
    currency: Result<bool, CurrencyError>,
    renders: bool,
    answer: Result<(), DeliveryFailure>,
) -> Rig {
    rig_with(
        store,
        currency,
        renders,
        Transport::answering(answer),
        MailRelaySettings::default(),
    )
}

fn rig_with(
    store: Store,
    currency: Result<bool, CurrencyError>,
    renders: bool,
    transport: Transport,
    settings: MailRelaySettings,
) -> Rig {
    let store = Arc::new(store);
    let transport = Arc::new(transport);
    let beats = Arc::new(Beats::default());
    let relay = MailRelay::new(
        MailRelayPorts {
            store: Arc::<Store>::clone(&store),
            currency: Arc::new(Currency(currency)),
            renderer: Arc::new(Renderer(renders)),
            transport: Arc::<Transport>::clone(&transport),
            heartbeat: Arc::<Beats>::clone(&beats),
        },
        settings,
    );
    Rig {
        store,
        transport,
        beats,
        relay,
    }
}

/// The longest a run of the relay may take. Its clock is paused, so a run takes a moment.
///
/// A relay that spins never gives its thread back, so a time-out of its own runtime could not end
/// it: `#[timeout]` runs the test on a thread of its own and fails it from outside.
const RUN_LIMIT: Duration = Duration::from_secs(10);

/// Runs the relay for `time` on a clock that moves only while the relay waits, and answers what
/// that clock says the run took.
fn run_for(rig: &Rig, time: Duration) -> Duration {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(async {
            let started = tokio::time::Instant::now();
            rig.relay.run(tokio::time::sleep(time)).await;
            started.elapsed()
        })
}

fn sent(rig: &Rig) -> usize {
    rig.transport
        .sent
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .len()
}

#[tokio::test]
async fn a_current_mail_is_sent_with_its_deterministic_message_id_and_recorded() {
    let rig = rig(Store::with(claim(1, 0, true)), Ok(true), true, Ok(()));

    assert_eq!(rig.relay.run_once().await, Outcome::Sent);

    assert_eq!(rig.store.calls(), ["renew", "sent"]);
    assert_eq!(
        *rig.transport.sent.lock().unwrap(),
        ["abc@example.com".to_owned()]
    );
    assert_eq!(rig.beats.0.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn a_notice_without_a_token_is_sent_without_a_currency_check() {
    let rig = rig(
        Store::with(claim(1, 0, false)),
        Err(CurrencyError::Store),
        true,
        Ok(()),
    );

    assert_eq!(rig.relay.run_once().await, Outcome::Sent);
}

#[tokio::test]
async fn a_mail_whose_token_is_gone_is_skipped_and_nothing_is_sent() {
    let rig = rig(Store::with(claim(1, 0, true)), Ok(false), true, Ok(()));

    assert_eq!(rig.relay.run_once().await, Outcome::Skipped);

    assert_eq!(rig.store.calls(), ["skipped"]);
    assert_eq!(sent(&rig), 0);
}

#[tokio::test]
async fn a_currency_check_that_cannot_decide_puts_the_mail_back() {
    let (recorder, _guard) = LogRecorder::install();
    let rig = rig(
        Store::with(claim(1, 0, true)),
        Err(CurrencyError::Unregistered),
        true,
        Ok(()),
    );

    assert_eq!(rig.relay.run_once().await, Outcome::Retry);

    assert_eq!(rig.store.calls(), ["release:30:false"]);
    assert_eq!(sent(&rig), 0);
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::WARN);
    assert_eq!(
        lines[0].message,
        "the currency of a mail token could not be decided"
    );
    assert_eq!(
        lines[0].field("error"),
        Some("no currency check is registered for this kind of token")
    );
}

#[tokio::test]
async fn a_worker_that_lost_its_lease_sends_nothing() {
    let store = Store {
        fenced_from: Some(0),
        ..Store::with(claim(1, 0, true))
    };
    let rig = rig(store, Ok(true), true, Ok(()));

    assert_eq!(rig.relay.run_once().await, Outcome::Superseded);

    assert_eq!(rig.store.calls(), ["renew"]);
    assert_eq!(sent(&rig), 0);
}

#[rstest]
#[case::skip(Ok(false), Ok(()), 0)]
#[case::sent(Ok(true), Ok(()), 1)]
#[case::rejected(Ok(true), Err(DeliveryFailure::MessageRejected), 1)]
#[case::refused(Ok(true), Err(DeliveryFailure::PermanentRejection), 1)]
#[case::retry(Ok(true), Err(DeliveryFailure::Transient { rcpt_stage: false }), 1)]
#[tokio::test]
async fn an_outcome_that_another_worker_fenced_out_is_not_ours_to_report(
    #[case] currency: Result<bool, CurrencyError>,
    #[case] answer: Result<(), DeliveryFailure>,
    #[case] fenced_from: usize,
) {
    let store = Store {
        fenced_from: Some(fenced_from),
        ..Store::with(claim(1, 0, true))
    };
    let rig = rig(store, currency, true, answer);

    assert_eq!(rig.relay.run_once().await, Outcome::Superseded);
}

#[rstest]
#[case(DeliveryFailure::PermanentRejection, FailureReason::PermanentRejection)]
#[case(DeliveryFailure::MessageRejected, FailureReason::MessageRejected)]
#[tokio::test]
async fn a_refusal_for_good_fails_the_delivery_with_its_reason(
    #[case] refusal: DeliveryFailure,
    #[case] reason: FailureReason,
) {
    let rig = rig(Store::with(claim(1, 0, true)), Ok(true), true, Err(refusal));

    assert_eq!(rig.relay.run_once().await, Outcome::Failed(reason));

    assert_eq!(
        rig.store.calls(),
        ["renew".to_owned(), format!("failed:{}", reason.name())]
    );
}

#[rstest]
#[case::first(1, 0, false, "release:30:false")]
#[case::second(2, 0, false, "release:60:false")]
#[case::third(3, 0, false, "release:120:false")]
#[case::rcpt_counts(1, 1, true, "release:30:true")]
#[case::fifth_attempt_is_the_last(5, 0, false, "failed:max_attempts")]
#[case::rcpt_breaker(2, 2, true, "failed:rcpt_breaker_exhausted")]
#[tokio::test]
async fn a_temporary_failure_waits_longer_each_time_until_the_attempts_or_the_breaker_run_out(
    #[case] attempts: u32,
    #[case] rcpt_failures: u32,
    #[case] rcpt_stage: bool,
    #[case] recorded: &str,
) {
    let rig = rig(
        Store::with(claim(attempts, rcpt_failures, true)),
        Ok(true),
        true,
        Err(DeliveryFailure::Transient { rcpt_stage }),
    );

    rig.relay.run_once().await;

    assert_eq!(rig.store.calls().last().map(String::as_str), Some(recorded));
}

#[tokio::test]
async fn the_wait_between_attempts_never_exceeds_the_cap() {
    let rig = rig(
        Store::with(claim(4, 0, true)),
        Ok(true),
        true,
        Err(DeliveryFailure::Transient { rcpt_stage: false }),
    );
    let relay = MailRelay::new(
        MailRelayPorts {
            store: Arc::<Store>::clone(&rig.store),
            currency: Arc::new(Currency(Ok(true))),
            renderer: Arc::new(Renderer(true)),
            transport: Arc::<Transport>::clone(&rig.transport),
            heartbeat: Arc::<Beats>::clone(&rig.beats),
        },
        MailRelaySettings {
            retry_cap: Duration::from_secs(100),
            ..MailRelaySettings::default()
        },
    );

    relay.run_once().await;

    assert_eq!(
        rig.store.calls().last().map(String::as_str),
        Some("release:100:false")
    );
}

#[tokio::test]
async fn a_mail_that_cannot_be_rendered_fails_for_good() {
    let (recorder, _guard) = LogRecorder::install();
    let rig = rig(Store::with(claim(1, 0, true)), Ok(true), false, Ok(()));

    assert_eq!(
        rig.relay.run_once().await,
        Outcome::Failed(FailureReason::MessageRejected)
    );
    assert_eq!(sent(&rig), 0);
    let lines = recorder.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].level, tracing::Level::ERROR);
    assert_eq!(lines[0].message, "a mail could not be rendered");
    assert!(
        lines[0]
            .field("error")
            .is_some_and(|error| !error.is_empty())
    );
}

#[tokio::test]
async fn nothing_due_is_an_idle_round_and_a_broken_store_is_a_logged_one() {
    let (recorder, _guard) = LogRecorder::install();
    let idle = rig(Store::default(), Ok(true), true, Ok(()));
    let broken = rig(
        Store {
            claims: Mutex::new(VecDeque::from([Err(MailStoreError)])),
            ..Store::default()
        },
        Ok(true),
        true,
        Ok(()),
    );
    let failing = rig(
        Store {
            broken: true,
            ..Store::with(claim(1, 0, true))
        },
        Ok(true),
        true,
        Ok(()),
    );

    assert_eq!(idle.relay.run_once().await, Outcome::Idle);
    assert_eq!(recorder.lines(), []);
    assert_eq!(broken.relay.run_once().await, Outcome::Idle);
    assert_eq!(failing.relay.run_once().await, Outcome::Idle);

    // One line for the claim that failed and one for the outcome that could not be recorded.
    let lines = recorder.lines();
    assert_eq!(lines.len(), 2);
    for line in lines {
        assert_eq!(line.level, tracing::Level::WARN);
        assert_eq!(
            line.message,
            "the mail relay could not use the delivery store"
        );
        assert_eq!(line.field("error"), Some("the mail delivery store failed"));
    }
}

#[rstest]
#[timeout(RUN_LIMIT)]
fn the_loop_works_until_told_to_stop_and_waits_only_when_idle() {
    let rig = rig(Store::with(claim(1, 0, true)), Ok(true), true, Ok(()));

    run_for(&rig, Duration::from_secs(12));

    // One delivery, then idle rounds 5 s apart: at 0 s, 5 s and 10 s.
    assert_eq!(sent(&rig), 1);
    assert_eq!(rig.beats.0.load(Ordering::Relaxed), 4);
}

/// A store that holds `count` due deliveries.
fn due(count: usize) -> Store {
    Store {
        claims: Mutex::new((0..count).map(|_| Ok(Some(claim(1, 0, true)))).collect()),
        ..Store::default()
    }
}

fn slow_rig(count: usize, concurrency: usize, delay: Duration) -> Rig {
    rig_with(
        due(count),
        Ok(true),
        true,
        Transport {
            delay,
            ..Transport::answering(Ok(()))
        },
        MailRelaySettings {
            concurrency,
            ..MailRelaySettings::default()
        },
    )
}

fn peak(rig: &Rig) -> usize {
    rig.transport.peak.load(Ordering::SeqCst)
}

#[rstest]
#[case(4, 4, 4)]
#[case(4, 2, 2)]
#[case(4, 1, 1)]
#[case(4, 0, 1)]
#[timeout(RUN_LIMIT)]
fn deliveries_are_settled_together_up_to_the_concurrency(
    #[case] count: usize,
    #[case] concurrency: usize,
    #[case] expected_peak: usize,
) {
    let rig = slow_rig(count, concurrency, Duration::from_secs(1));

    run_for(&rig, Duration::from_secs(30));

    assert_eq!(sent(&rig), count);
    assert_eq!(peak(&rig), expected_peak);
    assert_eq!(
        rig.store
            .calls()
            .iter()
            .filter(|call| *call == "sent")
            .count(),
        count
    );
}

#[rstest]
#[timeout(RUN_LIMIT)]
fn a_relay_that_settles_together_takes_the_time_of_one_mail_per_batch() {
    let rig = slow_rig(8, 8, Duration::from_secs(1));

    // The relay stops as soon as the eight mails are recorded: one second of sending, not eight.
    let elapsed = run_for(&rig, Duration::from_millis(1_500));

    assert_eq!(sent(&rig), 8);
    assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
}

#[rstest]
#[timeout(RUN_LIMIT)]
fn a_stop_waits_for_the_deliveries_in_flight_and_claims_no_more() {
    let rig = slow_rig(3, 1, Duration::from_secs(10));

    run_for(&rig, Duration::from_secs(1));

    // The first mail was under way at the stop: it is sent and recorded, the others stay due.
    assert_eq!(sent(&rig), 1);
    assert_eq!(
        rig.store.calls(),
        vec!["renew".to_owned(), "sent".to_owned()]
    );
}

#[rstest]
#[timeout(RUN_LIMIT)]
fn a_failing_claim_waits_the_idle_time_and_asks_again() {
    let store = Store {
        claims: Mutex::new(VecDeque::from([
            Err(MailStoreError),
            Ok(Some(claim(1, 0, true))),
        ])),
        ..Store::default()
    };
    let rig = rig(store, Ok(true), true, Ok(()));

    run_for(&rig, Duration::from_secs(6));

    assert_eq!(sent(&rig), 1);
}

#[rstest]
#[timeout(RUN_LIMIT)]
fn a_delivery_in_flight_is_recorded_while_the_next_claim_is_running() {
    let store = Store {
        claim_delay: Duration::from_secs(5),
        ..due(2)
    };
    let rig = rig_with(
        store,
        Ok(true),
        true,
        Transport {
            delay: Duration::from_secs(1),
            ..Transport::answering(Ok(()))
        },
        MailRelaySettings {
            concurrency: 2,
            ..MailRelaySettings::default()
        },
    );

    run_for(&rig, Duration::from_secs(12));

    let order = rig
        .store
        .order
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    // The first mail is sent one second into the second claim, which ends five seconds in.
    assert_eq!(&order[..3], ["claimed", "sent", "claimed"]);
}
