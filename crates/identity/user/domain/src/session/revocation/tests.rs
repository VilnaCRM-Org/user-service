use super::RevocationReason;

#[test]
fn every_reason_reads_back_from_its_text() {
    for reason in RevocationReason::ALL {
        assert_eq!(RevocationReason::parse(reason.as_str()), Ok(reason));
    }
}

#[test]
fn the_texts_are_the_php_values() {
    let texts: Vec<&str> = RevocationReason::ALL.map(RevocationReason::as_str).to_vec();

    assert_eq!(
        texts,
        [
            "user_initiated",
            "logout",
            "password_reset",
            "password_change",
            "two_factor_enabled",
            "email_change",
            "grace_period_expired",
            "superseded_rotation",
            "double_grace_use",
        ]
    );
}

#[test]
fn an_unknown_text_is_refused_with_the_text() {
    let error = RevocationReason::parse("because").unwrap_err();

    assert_eq!(error.value, "because");
    assert_eq!(error.to_string(), "`because` is not a revocation reason");
}
