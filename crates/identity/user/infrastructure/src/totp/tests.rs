use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use totp_rs::{Builder, Secret};
use user_domain::two_factor::recovery_code::is_valid_format;
use user_domain::two_factor::{RecoveryCodeGenerator as _, TotpGenerator as _, TotpVerifier as _};

use super::{
    RandomRecoveryCodeGenerator, RandomTotpGenerator, TotpRsVerifier, generate_with,
    secret_from_bytes,
};

/// The secret of RFC 6238 appendix B, `12345678901234567890`, in base32.
const RFC_SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .unwrap()
}

#[test]
fn the_rfc_6238_vectors_are_accepted_in_their_own_step() {
    let verifier = TotpRsVerifier;

    assert_eq!(
        verifier.resolve_accepted_timestep(RFC_SECRET, "287082", at(59)),
        Some(1)
    );
    assert_eq!(
        verifier.resolve_accepted_timestep(RFC_SECRET, "081804", at(1_111_111_109)),
        Some(37_037_036)
    );
    assert_eq!(
        verifier.resolve_accepted_timestep(RFC_SECRET, "050471", at(1_111_111_111)),
        Some(37_037_037)
    );
}

#[test]
fn the_previous_window_is_accepted_and_reports_its_own_step() {
    // The code of step 1 (59 s), checked during step 2 (60..89 s).
    assert_eq!(
        TotpRsVerifier.resolve_accepted_timestep(RFC_SECRET, "287082", at(75)),
        Some(1)
    );
}

#[test]
fn older_and_future_windows_are_rejected() {
    // Two steps later.
    assert_eq!(
        TotpRsVerifier.resolve_accepted_timestep(RFC_SECRET, "287082", at(100)),
        None
    );
    // The code of step 2 checked during step 1.
    let next = Builder::new()
        .with_secret(Secret::try_from_base32(RFC_SECRET).unwrap())
        .build_noncompliant()
        .generate(60)
        .to_string();
    assert_eq!(
        TotpRsVerifier.resolve_accepted_timestep(RFC_SECRET, &next, at(59)),
        None
    );
}

#[test]
fn at_the_start_of_time_there_is_no_previous_window() {
    let code = Builder::new()
        .with_secret(Secret::try_from_base32(RFC_SECRET).unwrap())
        .build_noncompliant()
        .generate(0)
        .to_string();

    assert_eq!(
        TotpRsVerifier.resolve_accepted_timestep(RFC_SECRET, &code, at(10)),
        Some(0)
    );
    assert_eq!(
        TotpRsVerifier.resolve_accepted_timestep(RFC_SECRET, "000000", at(10)),
        None
    );
}

#[test]
fn a_malformed_code_or_secret_is_rejected() {
    let verifier = TotpRsVerifier;

    assert_eq!(
        verifier.resolve_accepted_timestep(RFC_SECRET, "28708", at(59)),
        None
    );
    assert_eq!(
        verifier.resolve_accepted_timestep(RFC_SECRET, "28708a", at(59)),
        None
    );
    assert_eq!(
        verifier.resolve_accepted_timestep("not base32 !", "287082", at(59)),
        None
    );
    assert_eq!(
        verifier.resolve_accepted_timestep("", "287082", at(59)),
        None
    );
}

#[test]
fn a_generated_setup_verifies_its_own_code() {
    let setup = RandomTotpGenerator.create("user@example.com");
    let code = Builder::new()
        .with_secret(Secret::try_from_base32(&setup.secret).unwrap())
        .build_noncompliant()
        .generate(1_700_000_000)
        .to_string();

    assert_eq!(setup.secret.len(), 32);
    assert!(
        setup
            .secret
            .bytes()
            .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
    );
    assert!(
        setup
            .otpauth_uri
            .starts_with("otpauth://totp/VilnaCRM%3Auser%40example.com?issuer=VilnaCRM&secret=")
    );
    assert!(setup.otpauth_uri.ends_with(&setup.secret));
    assert_eq!(
        TotpRsVerifier.resolve_accepted_timestep(&setup.secret, &code, at(1_700_000_000)),
        Some(56_666_666)
    );
}

#[test]
fn two_setups_have_different_secrets() {
    assert_ne!(
        RandomTotpGenerator.create("a@b.c").secret,
        RandomTotpGenerator.create("a@b.c").secret
    );
}

#[test]
fn the_low_five_bits_choose_the_character() {
    assert_eq!(secret_from_bytes(&[0, 1, 25, 26, 31, 32, 255]), "ABZ27A7");
}

#[test]
fn a_generated_recovery_code_has_the_valid_format() {
    // The generator loops until a draw is usable: a bug that makes every draw unusable would hang
    // the test, so the draw runs on its own thread and the test gives up after a few seconds.
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ignored = sender.send((
            RandomRecoveryCodeGenerator.generate(),
            RandomRecoveryCodeGenerator.generate(),
        ));
    });
    let (code, other) = receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("the generator must answer");

    assert!(is_valid_format(&code));
    assert_eq!(code, code.to_uppercase());
    assert_ne!(code, other);
}

#[test]
fn unusable_draws_are_repeated_until_a_code_is_possible() {
    let mut draws = 0;
    let code = generate_with(|bytes| {
        draws += 1;
        // A buffer too small for a code would loop forever: fail instead of hanging.
        assert!(draws <= 3, "the third draw must have given a code");
        assert_eq!(bytes.len(), 8);
        bytes.fill(if draws < 3 { 255 } else { 2 });
    });

    assert_eq!(code, "CCCC-CCCC");
    assert_eq!(draws, 3);
}
