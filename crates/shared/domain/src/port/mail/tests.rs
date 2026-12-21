use rstest::rstest;

use super::{
    CurrencyError, DeliveryFailure, FailureReason, MailStoreError, MailTemplate, TokenKind,
};

#[test]
fn every_template_is_found_by_its_stored_name() {
    for template in MailTemplate::ALL {
        assert_eq!(MailTemplate::from_name(template.name()), Some(template));
    }
    assert_eq!(MailTemplate::from_name("welcome"), None);
}

#[test]
fn every_token_kind_is_found_by_its_stored_name() {
    for kind in TokenKind::ALL {
        assert_eq!(TokenKind::from_name(kind.name()), Some(kind));
    }
    assert_eq!(TokenKind::from_name("session"), None);
}

#[rstest]
#[case(FailureReason::PermanentRejection, "permanent_rejection")]
#[case(FailureReason::MessageRejected, "message_rejected")]
#[case(FailureReason::MaxAttempts, "max_attempts")]
#[case(FailureReason::LeaseExpired, "lease_expired")]
#[case(FailureReason::RcptBreakerExhausted, "rcpt_breaker_exhausted")]
fn a_failure_reason_has_the_name_of_its_column_value(
    #[case] reason: FailureReason,
    #[case] name: &str,
) {
    assert_eq!(reason.name(), name);
}

#[test]
fn the_errors_say_what_failed_and_no_detail() {
    assert_eq!(MailStoreError.to_string(), "the mail delivery store failed");
    assert_eq!(
        CurrencyError::Unregistered.to_string(),
        "no currency check is registered for this kind of token"
    );
    assert_eq!(CurrencyError::Store.to_string(), "the token store failed");
    assert_eq!(
        DeliveryFailure::PermanentRejection.to_string(),
        "the SMTP relay refused the recipient"
    );
    assert_eq!(
        DeliveryFailure::MessageRejected.to_string(),
        "the SMTP relay refused the message"
    );
    assert_eq!(
        DeliveryFailure::Transient { rcpt_stage: true }.to_string(),
        "the SMTP relay could not take the mail now"
    );
}
