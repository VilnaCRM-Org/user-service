use oauth_domain::pkce::ChallengeDigest as _;

use super::Sha256Challenges;

/// The example of RFC 7636 appendix B.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

#[test]
fn the_challenge_is_the_unpadded_base64url_of_the_sha256_of_the_verifier() {
    assert_eq!(Sha256Challenges::new().s256(VERIFIER), CHALLENGE);
}

#[test]
fn texts_are_equal_when_they_have_the_same_bytes() {
    let digest = Sha256Challenges::new();

    assert!(digest.equal(VERIFIER, VERIFIER));
    assert!(!digest.equal(VERIFIER, CHALLENGE));
    assert!(!digest.equal(VERIFIER, "short"));
}
