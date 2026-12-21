use proptest::prelude::*;
use rstest::rstest;
use user_domain::credential::{TokenGenerator as _, TokenHash as _};

use super::{RandomTokenGenerator, Sha256TokenHash};

const ABC_DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const EMPTY_DIGEST: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

#[rstest]
#[case("abc", ABC_DIGEST)]
#[case("", EMPTY_DIGEST)]
fn digests_with_sha256_in_lower_case_hex(#[case] token: &str, #[case] expected: &str) {
    assert_eq!(Sha256TokenHash::new().digest(token), expected);
}

#[test]
fn a_candidate_matches_the_hash_of_the_token() {
    assert!(Sha256TokenHash::new().matches("abc", ABC_DIGEST));
}

#[rstest]
#[case::other_token("abd", ABC_DIGEST)]
#[case::the_stored_hash_itself(ABC_DIGEST, ABC_DIGEST)]
#[case::empty_stored_hash("abc", "")]
#[case::short_stored_hash("abc", "ba7816bf")]
#[case::upper_case_stored_hash(
    "abc",
    "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
)]
fn rejects_everything_but_the_token_of_the_hash(#[case] candidate: &str, #[case] stored: &str) {
    assert!(!Sha256TokenHash::new().matches(candidate, stored));
}

#[rstest]
#[case(0, 0)]
#[case(1, 2)]
#[case(16, 32)]
#[case(32, 64)]
fn generates_hex_of_twice_the_byte_length(#[case] byte_length: usize, #[case] hex_length: usize) {
    let token = RandomTokenGenerator::new().generate(byte_length);

    assert_eq!(token.len(), hex_length);
    assert!(
        token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
}

#[rstest]
#[case(0, 0)]
#[case(1, 2)]
#[case(32, 43)]
fn generates_unpadded_url_safe_base64(#[case] byte_length: usize, #[case] length: usize) {
    let token = RandomTokenGenerator::new().generate_url_safe(byte_length);

    assert_eq!(token.len(), length);
    assert!(
        token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    );
}

#[test]
fn url_safe_tokens_differ() {
    let generator = RandomTokenGenerator::new();

    assert_ne!(
        generator.generate_url_safe(16),
        generator.generate_url_safe(16)
    );
}

#[test]
fn generated_tokens_differ() {
    let generator = RandomTokenGenerator::new();

    assert_ne!(generator.generate(16), generator.generate(16));
}

proptest! {
    #[test]
    fn the_digest_is_64_hex_characters_and_matches_only_its_own_token(token in "\\PC{0,40}") {
        let hasher = Sha256TokenHash::new();
        let digest = hasher.digest(&token);

        prop_assert_eq!(digest.len(), 64);
        prop_assert!(hasher.matches(&token, &digest));
        prop_assert!(!hasher.matches(&digest, &digest));
    }
}
