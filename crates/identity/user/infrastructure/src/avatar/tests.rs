use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::{DynamicImage, ExtendedColorType, ImageEncoder as _, ImageFormat, Rgba, RgbaImage};
use rstest::rstest;
use user_domain::avatar::{
    AvatarError, AvatarLimits, AvatarProcessingError, AvatarProcessor as _, OUTPUT_SIZE,
    SERVING_BUDGET_BYTES,
};

use super::{ImageAvatarProcessor, decode_limits, decode_within};

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const YELLOW: [u8; 3] = [255, 255, 0];

const LIMITS: AvatarLimits = AvatarLimits {
    bytes: 2_097_152,
    dimension: 4096,
    pixels: 16_000_000,
};

fn processor() -> ImageAvatarProcessor {
    ImageAvatarProcessor::new(LIMITS)
}

fn color(rgb: [u8; 3]) -> Rgba<u8> {
    Rgba([rgb[0], rgb[1], rgb[2], 255])
}

/// Four colour blocks: red top left, green top right, blue bottom left, yellow bottom right.
pub(super) fn quadrants(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        match (x < width / 2, y < height / 2) {
            (true, true) => color(RED),
            (false, true) => color(GREEN),
            (true, false) => color(BLUE),
            (false, false) => color(YELLOW),
        }
    })
}

/// The JPEG of `image`, with an EXIF block that holds `orientation` when given.
pub(super) fn jpeg(image: &RgbaImage, orientation: Option<u16>) -> Vec<u8> {
    let rgb = DynamicImage::ImageRgba8(image.clone()).to_rgb8();
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, 100)
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )
        .unwrap();
    match orientation {
        Some(value) => with_exif_orientation(&bytes, value),
        None => bytes,
    }
}

/// Inserts an APP1 segment with an EXIF orientation behind the start-of-image marker.
fn with_exif_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
    let mut segment = vec![0xFF, 0xE1, 0x00, 0x22];
    segment.extend_from_slice(b"Exif\0\0");
    segment.extend_from_slice(&[b'M', b'M', 0x00, 0x2A, 0x00, 0x00, 0x00, 0x08]);
    segment.extend_from_slice(&[0x00, 0x01, 0x01, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01]);
    segment.extend_from_slice(&orientation.to_be_bytes());
    segment.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    [&jpeg[..2], segment.as_slice(), &jpeg[2..]].concat()
}

pub(super) fn png(image: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .unwrap();
    bytes
}

fn webp(image: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    WebPEncoder::new_lossless(&mut bytes)
        .encode(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .unwrap();
    bytes
}

fn decode(webp_bytes: &[u8]) -> RgbaImage {
    image::load_from_memory_with_format(webp_bytes, ImageFormat::WebP)
        .unwrap()
        .into_rgba8()
}

fn assert_color(pixel: Rgba<u8>, expected: [u8; 3]) {
    for (channel, wanted) in pixel.0.iter().zip(expected) {
        assert!(
            channel.abs_diff(wanted) < 48,
            "pixel {pixel:?} is not close to {expected:?}"
        );
    }
}

/// The colours at the centres of the four quadrants of a 512×512 image.
fn corners(image: &RgbaImage) -> [Rgba<u8>; 4] {
    [(128, 128), (384, 128), (128, 384), (384, 384)].map(|(x, y)| *image.get_pixel(x, y))
}

fn invalid(error: AvatarError) -> AvatarProcessingError {
    AvatarProcessingError::Invalid(error)
}

#[rstest]
#[case::jpeg(jpeg(&quadrants(64, 64), None))]
#[case::png(png(&quadrants(64, 64)))]
#[case::webp(webp(&quadrants(64, 64)))]
fn turns_every_accepted_type_into_a_square_webp_without_metadata(#[case] upload: Vec<u8>) {
    let output = processor().process(&upload).unwrap();

    assert_eq!(&output[..4], b"RIFF");
    assert_eq!(&output[8..12], b"WEBP");
    for chunk in [b"EXIF".as_slice(), b"XMP ", b"ICCP"] {
        assert!(!output.windows(4).any(|window| window == chunk));
    }
    let image = decode(&output);
    assert_eq!((image.width(), image.height()), (OUTPUT_SIZE, OUTPUT_SIZE));
}

#[rstest]
#[case::upright_by_default(None, [RED, GREEN, BLUE, YELLOW])]
#[case::orientation_1(Some(1), [RED, GREEN, BLUE, YELLOW])]
#[case::orientation_2(Some(2), [GREEN, RED, YELLOW, BLUE])]
#[case::orientation_3(Some(3), [YELLOW, BLUE, GREEN, RED])]
#[case::orientation_4(Some(4), [BLUE, YELLOW, RED, GREEN])]
#[case::orientation_5(Some(5), [RED, BLUE, GREEN, YELLOW])]
#[case::orientation_6(Some(6), [BLUE, RED, YELLOW, GREEN])]
#[case::orientation_7(Some(7), [YELLOW, GREEN, BLUE, RED])]
#[case::orientation_8(Some(8), [GREEN, YELLOW, RED, BLUE])]
#[case::unknown_0(Some(0), [RED, GREEN, BLUE, YELLOW])]
#[case::unknown_9(Some(9), [RED, GREEN, BLUE, YELLOW])]
fn applies_the_exif_orientation(#[case] orientation: Option<u16>, #[case] expected: [[u8; 3]; 4]) {
    let upload = jpeg(&quadrants(64, 64), orientation);

    let image = decode(&processor().process(&upload).unwrap());

    for (pixel, wanted) in corners(&image).into_iter().zip(expected) {
        assert_color(pixel, wanted);
    }
}

#[rstest]
#[case::landscape(96, 64)]
#[case::portrait(64, 96)]
fn crops_the_largest_centred_square(#[case] width: u32, #[case] height: u32) {
    let source = RgbaImage::from_fn(width, height, |x, y| {
        let strip = |value: u32, length: u32| value < 16 || value >= length.saturating_sub(16);
        let outside = (width > height && strip(x, width)) || (height > width && strip(y, height));
        if outside { color(RED) } else { color(GREEN) }
    });

    let image = decode(&processor().process(&png(&source)).unwrap());

    for (x, y) in [(0, 0), (511, 0), (0, 511), (511, 511)] {
        assert_color(*image.get_pixel(x, y), GREEN);
    }
}

#[test]
fn crops_the_square_of_the_upright_image_when_the_orientation_turns_it() {
    let source = RgbaImage::from_fn(
        96,
        64,
        |x, _| if x < 16 { color(RED) } else { color(GREEN) },
    );
    let upload = jpeg(&source, Some(6));

    let image = decode(&processor().process(&upload).unwrap());

    // Turned a quarter, the stored 96×64 image is 64×96 and its square is the centre of the height:
    // the red strip, which was at the left, is now at the top and cropped away.
    assert_color(*image.get_pixel(256, 5), GREEN);
    assert_color(*image.get_pixel(256, 256), GREEN);
}

#[test]
fn keeps_the_transparency_of_the_upload() {
    let source = RgbaImage::from_fn(64, 64, |x, _| {
        if x < 32 {
            Rgba([10, 20, 30, 0])
        } else {
            Rgba([10, 20, 30, 255])
        }
    });

    let image = decode(&processor().process(&png(&source)).unwrap());

    assert_eq!(image.get_pixel(100, 256)[3], 0);
    assert_eq!(image.get_pixel(400, 256)[3], 255);
}

#[test]
fn stays_under_the_serving_budget_for_the_worst_case_of_noise() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let noise = RgbaImage::from_fn(600, 600, |_, _| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let bytes = state.to_be_bytes();
        Rgba([bytes[0], bytes[2], bytes[4], bytes[6]])
    });
    let limits = AvatarLimits {
        bytes: 10_000_000,
        ..LIMITS
    };

    let output = ImageAvatarProcessor::new(limits)
        .process(&png(&noise))
        .unwrap();

    assert!(output.len() <= SERVING_BUDGET_BYTES);
}

#[rstest]
#[case::empty(vec![])]
#[case::text(b"not an image".to_vec())]
#[case::gif(b"GIF89a\x20\x00\x20\x00\x00\x00\x00;".to_vec())]
#[case::jpeg_signature_only(vec![0xFF, 0xD8, 0xFF])]
#[case::png_signature_only(vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])]
#[case::riff_wave(b"RIFF\x04\x00\x00\x00WAVE".to_vec())]
fn refuses_bytes_that_are_not_an_accepted_image(#[case] upload: Vec<u8>) {
    assert_eq!(
        processor().process(&upload),
        Err(invalid(AvatarError::NotAccepted))
    );
}

#[test]
fn refuses_an_upload_above_the_byte_limit_before_looking_at_it() {
    let limits = AvatarLimits {
        bytes: 10,
        ..LIMITS
    };

    assert_eq!(
        ImageAvatarProcessor::new(limits).process(&[0; 11]),
        Err(invalid(AvatarError::TooManyBytes { max_bytes: 10 }))
    );
}

#[rstest]
#[case::narrow(31, 64)]
#[case::flat(64, 31)]
fn refuses_an_image_below_32_pixels(#[case] width: u32, #[case] height: u32) {
    let upload = png(&quadrants(width, height));

    assert_eq!(
        processor().process(&upload),
        Err(invalid(AvatarError::TooSmall))
    );
}

#[test]
fn refuses_an_image_above_the_dimension_limit() {
    let limits = AvatarLimits {
        dimension: 64,
        ..LIMITS
    };

    assert_eq!(
        ImageAvatarProcessor::new(limits).process(&png(&quadrants(65, 40))),
        Err(invalid(AvatarError::TooLargeDimension {
            max_dimension: 64
        }))
    );
}

#[test]
fn refuses_an_image_above_the_pixel_limit() {
    let limits = AvatarLimits {
        pixels: 4_000,
        ..LIMITS
    };

    assert_eq!(
        ImageAvatarProcessor::new(limits).process(&png(&quadrants(64, 64))),
        Err(invalid(AvatarError::TooManyPixels { max_pixels: 4_000 }))
    );
}

#[test]
fn refuses_an_image_whose_data_is_cut_off() {
    let upload = png(&quadrants(64, 64));
    let cut = &upload[..upload.len() - 40];

    assert_eq!(
        processor().process(cut),
        Err(invalid(AvatarError::Undecodable))
    );
}

/// A PNG header that claims `width` × `height` RGBA pixels, followed by a truncated data chunk.
fn png_claiming(width: u32, height: u32) -> Vec<u8> {
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", header.as_slice()), (b"IDAT", &[0x78, 0x01][..])] {
        bytes.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        let mut chunk = kind.to_vec();
        chunk.extend_from_slice(data);
        bytes.extend_from_slice(&chunk);
        bytes.extend_from_slice(&crc32(&chunk).to_be_bytes());
    }
    bytes
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[test]
fn the_decoder_may_allocate_only_what_the_pixel_limit_needs() {
    let limits = decode_limits(&LIMITS);

    assert_eq!(limits.max_image_width, Some(4096));
    assert_eq!(limits.max_image_height, Some(4096));
    assert_eq!(limits.max_alloc, Some(16_000_000 * 8 + 16 * 1024 * 1024));
}

#[test]
fn a_header_that_claims_more_than_the_allocation_limit_is_not_decoded() {
    let mut limits = decode_limits(&LIMITS);
    limits.max_alloc = Some(1024 * 1024);

    let outcome = decode_within(&png_claiming(4000, 4000), ImageFormat::Png, limits);

    assert_eq!(outcome.unwrap_err(), AvatarError::Undecodable);
}

#[test]
fn a_header_that_claims_a_huge_image_is_the_invalid_image_answer() {
    assert_eq!(
        processor().process(&png_claiming(60_000, 60_000)),
        Err(invalid(AvatarError::TooLargeDimension {
            max_dimension: 4096
        }))
    );
}

#[test]
fn an_image_over_the_decoder_limits_is_undecodable() {
    let decoder = decode_limits(&AvatarLimits {
        dimension: 32,
        ..LIMITS
    });

    let outcome = decode_within(&png(&quadrants(64, 64)), ImageFormat::Png, decoder);

    assert_eq!(outcome.unwrap_err(), AvatarError::Undecodable);
}
