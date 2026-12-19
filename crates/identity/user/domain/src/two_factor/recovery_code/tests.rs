use std::time::{Duration, SystemTime};

use proptest::prelude::*;
use rstest::rstest;

use super::{COUNT, RecoveryCode, SEGMENT_LENGTH, code_from_bytes, is_valid_format};

#[test]
fn a_batch_holds_eight_codes_of_two_segments_of_four() {
    assert_eq!(COUNT, 8);
    assert_eq!(SEGMENT_LENGTH, 4);
}

#[test]
fn a_new_code_is_unused_until_it_is_marked() {
    let mut code = RecoveryCode::new("c1".to_owned(), "u1".to_owned(), "hash".to_owned());
    assert!(!code.is_used());

    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(5);
    code.mark_as_used(at);

    assert!(code.is_used());
    assert_eq!(code.used_at, Some(at));
}

#[rstest]
#[case("ABCD-1234", true)]
#[case("abcd-1234", true)]
#[case("aB1d-Z234", true)]
#[case("ABCD1234", false)]
#[case("ABC-12345", false)]
#[case("ABCDE-123", false)]
#[case("ABCD-12-34", false)]
#[case("ABCD-12 4", false)]
#[case("ABCD_1234", false)]
#[case("ÄBCD-1234", false)]
#[case("", false)]
fn the_format_is_two_segments_of_four_letters_or_digits(
    #[case] code: &str,
    #[case] expected: bool,
) {
    assert_eq!(is_valid_format(code), expected);
}

#[test]
fn bytes_map_to_the_alphabet_in_order() {
    assert_eq!(
        code_from_bytes(&[0, 1, 25, 26, 27, 35, 36, 71]).as_deref(),
        Some("ABZ0-19A9")
    );
}

#[test]
fn biased_bytes_are_rejected_and_extra_bytes_ignored() {
    let bytes = [252, 255, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1];
    assert_eq!(code_from_bytes(&bytes).as_deref(), Some("AAAA-AAAA"));
}

#[test]
fn the_last_unbiased_byte_is_accepted() {
    assert_eq!(code_from_bytes(&[251; 8]).as_deref(), Some("9999-9999"));
}

#[test]
fn too_few_usable_bytes_give_no_code() {
    assert_eq!(code_from_bytes(&[]), None);
    assert_eq!(code_from_bytes(&[0; 7]), None);
    assert_eq!(code_from_bytes(&[255; 20]), None);
}

#[test]
fn the_first_rejected_byte_is_rejected_and_the_last_accepted_one_is_not() {
    assert_eq!(code_from_bytes(&[252; 8]), None);
    assert_eq!(code_from_bytes(&[251; 8]).as_deref(), Some("9999-9999"));
}

proptest! {
    #[test]
    fn a_built_code_always_has_the_valid_format(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
        if let Some(code) = code_from_bytes(&bytes) {
            prop_assert!(is_valid_format(&code));
            prop_assert_eq!(code.to_uppercase(), code);
        }
    }
}
