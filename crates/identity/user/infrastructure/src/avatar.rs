//! The avatar image pipeline: validation by content, EXIF orientation, a centred square crop and
//! re-encoding to a 512×512 WebP without metadata.

mod orientation;

use std::io::Cursor;

use image::codecs::webp::WebPEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, ExtendedColorType, ImageFormat, ImageReader, Limits, RgbaImage};
use user_domain::avatar::{
    AvatarError, AvatarFormat, AvatarLimits, AvatarProcessingError, AvatarProcessor, OUTPUT_SIZE,
};

use orientation::Orientation;

/// Processes uploads with the `image` crate and reads the orientation with `kamadak-exif`.
///
/// The bytes, the dimensions and the pixel count are checked before the image is decoded. The
/// result is a lossless WebP: the encoder of the `image` crate has no lossy mode, and a 512×512
/// image stays far below the serving budget.
#[derive(Debug, Clone, Copy)]
pub struct ImageAvatarProcessor {
    limits: AvatarLimits,
}

impl ImageAvatarProcessor {
    /// Creates the processor with the limits of the configuration.
    #[must_use]
    pub const fn new(limits: AvatarLimits) -> Self {
        Self { limits }
    }

    fn run(&self, contents: &[u8]) -> Result<Vec<u8>, AvatarProcessingError> {
        self.limits.check_bytes(contents.len())?;
        let format = AvatarFormat::sniff(contents).ok_or(AvatarError::NotAccepted)?;
        let image_format = image_format(format);
        let (width, height) = dimensions(contents, image_format)?;
        self.limits.check_dimensions(width, height)?;
        let orientation = Orientation::read(contents);
        let decoded = decode_within(contents, image_format, decode_limits(&self.limits))?;
        let square = crop_square(&decoded.into_rgba8(), orientation);
        let resized = imageops::resize(&square, OUTPUT_SIZE, OUTPUT_SIZE, FilterType::Lanczos3);
        encode(&orientation.apply(&resized))
    }
}

impl AvatarProcessor for ImageAvatarProcessor {
    fn process(&self, contents: &[u8]) -> Result<Vec<u8>, AvatarProcessingError> {
        self.run(contents)
    }
}

const fn image_format(format: AvatarFormat) -> ImageFormat {
    match format {
        AvatarFormat::Jpeg => ImageFormat::Jpeg,
        AvatarFormat::Png => ImageFormat::Png,
        AvatarFormat::WebP => ImageFormat::WebP,
    }
}

/// The most bytes per pixel that a decoder may hold: 16-bit RGBA.
const ALLOC_BYTES_PER_PIXEL: u64 = 8;

/// The room for what a decoder holds besides the pixels (row buffers, the inflate window).
const ALLOC_MARGIN_BYTES: u64 = 16 * 1024 * 1024;

/// The limits of the decoder: the width and height of the upload, and an allocation that fits the
/// pixels it may have, so that no header makes the decoder ask for more.
fn decode_limits(limits: &AvatarLimits) -> Limits {
    let mut decoder = Limits::default();
    decoder.max_image_width = Some(limits.dimension);
    decoder.max_image_height = Some(limits.dimension);
    decoder.max_alloc = Some(
        limits
            .pixels
            .saturating_mul(ALLOC_BYTES_PER_PIXEL)
            .saturating_add(ALLOC_MARGIN_BYTES),
    );
    decoder
}

/// Decodes the image within `limits`; an image over them is as undecodable as a corrupt one.
fn decode_within(
    contents: &[u8],
    format: ImageFormat,
    limits: Limits,
) -> Result<DynamicImage, AvatarError> {
    let mut reader = ImageReader::with_format(Cursor::new(contents), format);
    reader.limits(limits);
    reader.decode().ok().ok_or(AvatarError::Undecodable)
}

/// The dimensions from the header only; a header that cannot be read means the bytes are not an
/// image of the accepted type.
fn dimensions(contents: &[u8], format: ImageFormat) -> Result<(u32, u32), AvatarError> {
    ImageReader::with_format(Cursor::new(contents), format)
        .into_dimensions()
        .ok()
        .ok_or(AvatarError::NotAccepted)
}

/// The largest centred square of the image as it will look once upright, cut from the stored
/// pixels so that the bitmap that is rotated afterwards is small.
fn crop_square(image: &RgbaImage, orientation: Orientation) -> RgbaImage {
    let (x, y, side) = orientation.square_in_source(image.width(), image.height());
    imageops::crop_imm(image, x, y, side, side).to_image()
}

fn encode(image: &RgbaImage) -> Result<Vec<u8>, AvatarProcessingError> {
    let mut output = Vec::new();
    WebPEncoder::new_lossless(&mut output)
        .encode(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .ok()
        .ok_or(AvatarProcessingError::EncodingFailed)?;
    Ok(output)
}

#[cfg(test)]
mod tests;
