use proptest::prelude::*;
use rstest::rstest;
use shared_domain::{Uuid, UuidGenerator};

use super::{
    AvatarError, AvatarFormat, AvatarLimits, AvatarProcessingError, MIN_DIMENSION, generate_key,
};
use crate::user::AvatarKey;

const LIMITS: AvatarLimits = AvatarLimits {
    bytes: 100,
    dimension: 4096,
    pixels: 16_000_000,
};

#[derive(Debug)]
struct FixedIds(u128);

impl UuidGenerator for FixedIds {
    fn generate(&self) -> Uuid {
        Uuid::from_uuid(uuid::Uuid::from_u128(self.0))
    }
}

#[rstest]
#[case(
    AvatarError::MissingPart,
    "A multipart file part named \"avatar\" is required."
)]
#[case(AvatarError::UploadFailed, "The file could not be uploaded.")]
#[case(
    AvatarError::TooManyBytes { max_bytes: 2_097_152 },
    "The image must not be larger than 2097152 bytes."
)]
#[case(
    AvatarError::NotAccepted,
    "Only JPEG, PNG and WebP images are accepted."
)]
#[case(AvatarError::TooSmall, "The image must be at least 32x32 pixels.")]
#[case(
    AvatarError::TooLargeDimension { max_dimension: 4096 },
    "The image must not exceed 4096x4096 pixels."
)]
#[case(
    AvatarError::TooManyPixels { max_pixels: 16_000_000 },
    "The image must not exceed 16000000 pixels in total."
)]
#[case(AvatarError::Undecodable, "The image could not be decoded.")]
fn carries_the_eight_php_messages(#[case] error: AvatarError, #[case] message: &str) {
    assert_eq!(error.to_string(), message);
}

#[test]
fn a_processing_failure_is_either_the_client_or_the_encoder() {
    let invalid = AvatarProcessingError::from(AvatarError::TooSmall);

    assert_eq!(
        invalid,
        AvatarProcessingError::Invalid(AvatarError::TooSmall)
    );
    assert_eq!(
        invalid.to_string(),
        "The image must be at least 32x32 pixels."
    );
    assert_eq!(
        AvatarProcessingError::EncodingFailed.to_string(),
        "The image could not be encoded."
    );
}

#[rstest]
#[case::jpeg(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00], Some(AvatarFormat::Jpeg))]
#[case::png(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00], Some(AvatarFormat::Png))]
#[case::webp(b"RIFF\x10\x00\x00\x00WEBPVP8 ", Some(AvatarFormat::WebP))]
#[case::empty(&[], None)]
#[case::gif(b"GIF89a....", None)]
#[case::text(b"hello", None)]
#[case::riff_but_wave(b"RIFF\x10\x00\x00\x00WAVEfmt ", None)]
#[case::short_riff(b"RIFF\x10", None)]
#[case::broken_png_signature(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A], None)]
#[case::broken_jpeg_signature(&[0xFF, 0xD8, 0x00], None)]
fn sniffs_the_type_from_the_bytes(#[case] contents: &[u8], #[case] expected: Option<AvatarFormat>) {
    assert_eq!(AvatarFormat::sniff(contents), expected);
}

#[rstest]
#[case::empty(0, true)]
#[case::at_the_limit(100, true)]
#[case::above_the_limit(101, false)]
fn checks_the_byte_limit(#[case] length: usize, #[case] accepted: bool) {
    let result = LIMITS.check_bytes(length);

    assert_eq!(result.is_ok(), accepted);
    if !accepted {
        assert_eq!(result, Err(AvatarError::TooManyBytes { max_bytes: 100 }));
    }
}

#[rstest]
#[case::minimum(32, 32, Ok(()))]
#[case::width_below_minimum(31, 100, Err(AvatarError::TooSmall))]
#[case::height_below_minimum(100, 31, Err(AvatarError::TooSmall))]
#[case::maximum(4000, 4000, Ok(()))]
#[case::width_at_maximum(4096, 100, Ok(()))]
#[case::height_at_maximum(100, 4096, Ok(()))]
#[case::width_above_maximum(4097, 100, Err(AvatarError::TooLargeDimension { max_dimension: 4096 }))]
#[case::height_above_maximum(100, 4097, Err(AvatarError::TooLargeDimension { max_dimension: 4096 }))]
#[case::too_many_pixels(4096, 3907, Err(AvatarError::TooManyPixels { max_pixels: 16_000_000 }))]
#[case::exactly_the_pixel_limit(4000, 4000, Ok(()))]
#[case::small_wins_over_large(31, 5000, Err(AvatarError::TooSmall))]
fn checks_the_dimensions_in_the_php_order(
    #[case] width: u32,
    #[case] height: u32,
    #[case] expected: Result<(), AvatarError>,
) {
    assert_eq!(LIMITS.check_dimensions(width, height), expected);
}

#[test]
fn the_serving_budget_is_two_mebibytes() {
    assert_eq!(super::SERVING_BUDGET_BYTES, 2_097_152);
}

#[test]
fn the_minimum_dimension_is_32() {
    assert_eq!(MIN_DIMENSION, 32);
}

#[test]
fn a_generated_key_has_the_key_form() {
    let key = generate_key(&FixedIds(0x0123_4567_89AB_CDEF_0123_4567_89AB_CDEF));

    assert_eq!(key.as_str(), "0123456789abcdef0123456789abcdef.webp");
    assert_eq!(AvatarKey::parse(key.as_str()).unwrap(), key);
}

proptest! {
    #[test]
    fn a_generated_key_always_matches_the_php_pattern(value in any::<u128>()) {
        let key = generate_key(&FixedIds(value));

        prop_assert_eq!(AvatarKey::parse(key.as_str()), Ok(key));
    }
}
