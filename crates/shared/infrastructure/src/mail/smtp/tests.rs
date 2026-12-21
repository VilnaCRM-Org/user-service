use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use rstest::rstest;
use shared_domain::Clock;
use shared_domain::port::mail::{DeliveryFailure, MailTransport as _, RenderedMail};

use test_support::clock::FakeClock;

use super::{SmtpEncryption, SmtpSettings, SmtpSetupError, SmtpTransport, classify};

fn settings(encryption: SmtpEncryption) -> SmtpSettings {
    SmtpSettings {
        host: "127.0.0.1".to_owned(),
        port: 1,
        username: "user".to_owned(),
        password: "hunter2".to_owned(),
        encryption,
        timeout: Duration::from_millis(200),
        sender: "VilnaCRM <noreply@example.com>".to_owned(),
    }
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(FakeClock::at(UNIX_EPOCH))
}

fn mail(to: &str) -> RenderedMail {
    RenderedMail {
        message_id: "abc@example.com".to_owned(),
        to: to.to_owned(),
        subject: "Subject".to_owned(),
        html: "<p>html</p>".to_owned(),
        text: "text".to_owned(),
    }
}

#[rstest]
#[case(Some(550), true, DeliveryFailure::PermanentRejection)]
#[case(Some(551), true, DeliveryFailure::PermanentRejection)]
#[case(Some(553), true, DeliveryFailure::PermanentRejection)]
#[case(Some(552), true, DeliveryFailure::MessageRejected)]
#[case(Some(554), true, DeliveryFailure::MessageRejected)]
#[case(None, true, DeliveryFailure::MessageRejected)]
#[case(Some(450), false, DeliveryFailure::Transient { rcpt_stage: true })]
#[case(Some(451), false, DeliveryFailure::Transient { rcpt_stage: false })]
#[case(Some(421), false, DeliveryFailure::Transient { rcpt_stage: false })]
#[case(None, false, DeliveryFailure::Transient { rcpt_stage: false })]
fn a_reply_of_the_relay_decides_what_the_failure_means(
    #[case] status: Option<u16>,
    #[case] permanent: bool,
    #[case] expected: DeliveryFailure,
) {
    assert_eq!(classify(status, permanent), expected);
}

#[tokio::test]
async fn a_transport_is_built_for_every_kind_of_encryption_without_contacting_the_relay() {
    for encryption in [
        SmtpEncryption::None,
        SmtpEncryption::StartTls,
        SmtpEncryption::Tls,
    ] {
        assert!(SmtpTransport::new(&settings(encryption), clock()).is_ok());
    }
}

#[tokio::test]
async fn a_transport_without_credentials_is_built() {
    let mut anonymous = settings(SmtpEncryption::None);
    anonymous.username.clear();

    assert!(SmtpTransport::new(&anonymous, clock()).is_ok());
}

#[test]
fn a_sender_that_is_not_an_address_is_refused() {
    let mut broken = settings(SmtpEncryption::None);
    broken.sender = "not an address".to_owned();

    assert_eq!(
        SmtpTransport::new(&broken, clock()).unwrap_err(),
        SmtpSetupError::Sender
    );
}

#[test]
fn a_host_that_tls_cannot_name_is_refused_for_a_secured_connection() {
    for encryption in [SmtpEncryption::StartTls, SmtpEncryption::Tls] {
        let mut broken = settings(encryption);
        broken.host = "not a host".to_owned();

        assert_eq!(
            SmtpTransport::new(&broken, clock()).unwrap_err(),
            SmtpSetupError::Host
        );
    }
}

#[test]
fn the_debug_text_hides_the_credentials() {
    let text = format!("{:?}", settings(SmtpEncryption::None));

    assert!(!text.contains("hunter2"));
    assert!(text.contains("127.0.0.1"));
}

#[tokio::test]
async fn a_recipient_that_is_not_an_address_is_refused_for_good() {
    let transport = SmtpTransport::new(&settings(SmtpEncryption::None), clock()).unwrap();

    assert_eq!(
        transport.send(&mail("not an address")).await,
        Err(DeliveryFailure::PermanentRejection)
    );
}

#[tokio::test]
async fn an_unreachable_relay_is_a_temporary_failure() {
    let transport = SmtpTransport::new(&settings(SmtpEncryption::None), clock()).unwrap();

    assert_eq!(
        transport.send(&mail("user@example.com")).await,
        Err(DeliveryFailure::Transient { rcpt_stage: false })
    );
}

#[tokio::test]
async fn a_relay_that_accepts_the_connection_and_never_speaks_is_a_temporary_failure_at_the_timeout()
 {
    #[expect(
        clippy::disallowed_methods,
        reason = "the test opens the socket its subject talks to"
    )]
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut silent = settings(SmtpEncryption::None);
    silent.port = listener.local_addr().unwrap().port();
    silent.timeout = Duration::from_millis(100);
    let transport = SmtpTransport::new(&silent, clock()).unwrap();

    let started = tokio::time::Instant::now();
    let answer = transport.send(&mail("user@example.com")).await;

    assert_eq!(
        answer,
        Err(DeliveryFailure::Transient { rcpt_stage: false })
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}
