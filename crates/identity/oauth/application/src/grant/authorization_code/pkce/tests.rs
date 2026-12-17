use rstest::rstest;

use super::*;
use crate::fakes_authorization::FakeDigest;

/// The example of RFC 7636 appendix B.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

#[test]
fn the_names_round_trip_and_are_case_sensitive() {
    for method in ChallengeMethod::ALL {
        assert_eq!(ChallengeMethod::parse(method.as_str()), Some(method));
    }
    assert_eq!(ChallengeMethod::parse("s256"), None);
    assert_eq!(ChallengeMethod::parse("invalid"), None);
}

#[test]
fn s256_checks_the_digest_of_the_verifier() {
    assert!(ChallengeMethod::S256.verifies(&FakeDigest, VERIFIER, CHALLENGE));
    assert!(!ChallengeMethod::S256.verifies(&FakeDigest, CHALLENGE, CHALLENGE));
    assert!(!ChallengeMethod::S256.verifies(&FakeDigest, VERIFIER, VERIFIER));
}

#[test]
fn plain_compares_the_verifier_itself() {
    assert!(ChallengeMethod::Plain.verifies(&FakeDigest, VERIFIER, VERIFIER));
    assert!(!ChallengeMethod::Plain.verifies(&FakeDigest, VERIFIER, CHALLENGE));
    assert!(!ChallengeMethod::Plain.verifies(&FakeDigest, VERIFIER, "short"));
}

#[rstest]
#[case::the_shortest(&"a".repeat(43), true)]
#[case::the_longest(&"A-._~0z8".repeat(16), true)]
#[case::too_short(&"a".repeat(42), false)]
#[case::too_long(&"a".repeat(129), false)]
#[case::a_forbidden_character(&format!("{}+", "a".repeat(43)), false)]
#[case::a_newline(&format!("{}\n", "a".repeat(43)), false)]
fn the_length_and_the_alphabet_follow_the_rfc(#[case] text: &str, #[case] expected: bool) {
    assert_eq!(is_well_formed(text), expected);
}
