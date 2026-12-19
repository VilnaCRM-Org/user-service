//! The avatar image pipeline: validation by content, EXIF orientation, a centred square crop and
//! re-encoding to a 512×512 WebP without metadata.

mod orientation;

use std::io::Cursor;

use image::codecs::webp::WebPEncoder;
use image::imageops::{self, FilterType};
use image::{ExtendedColorType, ImageFormat, RgbaImage};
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
        let decoded = image::load_from_memory_with_format(contents, image_format)
            .ok()
            .ok_or(AvatarError::Undecodable)?;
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

/// The dimensions from the header only; a header that cannot be read means the bytes are not an
/// image of the accepted type.
fn dimensions(contents: &[u8], format: ImageFormat) -> Result<(u32, u32), AvatarError> {
    image::ImageReader::with_format(Cursor::new(contents), format)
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
