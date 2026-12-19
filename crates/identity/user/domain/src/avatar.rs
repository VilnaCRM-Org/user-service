//! The rules of the avatar image: which uploads are accepted, with which messages, and the port
//! that turns an upload into the stored image.
//!
//! The messages are the ones of the PHP service, character for character.

use shared_domain::UuidGenerator;

use crate::user::AvatarKey;

/// The side of the stored square image, in pixels.
pub const OUTPUT_SIZE: u32 = 512;

/// The shortest side that an upload may have, in pixels.
pub const MIN_DIMENSION: u32 = 32;

/// The largest size that a stored avatar may have, in bytes, which is the budget of serving it.
pub const SERVING_BUDGET_BYTES: usize = 2 * 1024 * 1024;

/// Why an upload is not accepted as an avatar. Every variant is a client error that answers 422
/// with its message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AvatarError {
    /// The request has no file part named `avatar`.
    #[error("A multipart file part named \"avatar\" is required.")]
    MissingPart,
    /// The file part did not arrive intact.
    #[error("The file could not be uploaded.")]
    UploadFailed,
    /// The file is larger than the byte limit.
    #[error("The image must not be larger than {max_bytes} bytes.")]
    TooManyBytes {
        /// The byte limit.
        max_bytes: u64,
    },
    /// The bytes are not a JPEG, PNG or WebP image.
    #[error("Only JPEG, PNG and WebP images are accepted.")]
    NotAccepted,
    /// The image is shorter than [`MIN_DIMENSION`] in one direction.
    #[error("The image must be at least {MIN_DIMENSION}x{MIN_DIMENSION} pixels.")]
    TooSmall,
    /// The image is longer than the dimension limit in one direction.
    #[error("The image must not exceed {max_dimension}x{max_dimension} pixels.")]
    TooLargeDimension {
        /// The dimension limit.
        max_dimension: u32,
    },
    /// The image has more pixels than the pixel limit.
    #[error("The image must not exceed {max_pixels} pixels in total.")]
    TooManyPixels {
        /// The pixel limit.
        max_pixels: u64,
    },
    /// The image could not be decoded.
    #[error("The image could not be decoded.")]
    Undecodable,
}

/// Why an upload could not be turned into an avatar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AvatarProcessingError {
    /// The upload is not acceptable, which is the fault of the client.
    #[error(transparent)]
    Invalid(#[from] AvatarError),
    /// The image could not be encoded, which is the fault of the service.
    #[error("The image could not be encoded.")]
    EncodingFailed,
}

/// The image types that are accepted, recognised by their first bytes and never by a file name or
/// a client-declared type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvatarFormat {
    /// JPEG.
    Jpeg,
    /// PNG.
    Png,
    /// WebP.
    WebP,
}

impl AvatarFormat {
    /// The type of the image that starts with `contents`, if it is an accepted one.
    #[must_use]
    pub fn sniff(contents: &[u8]) -> Option<Self> {
        if contents.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if contents.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
            Some(Self::Png)
        } else if is_webp(contents) {
            Some(Self::WebP)
        } else {
            None
        }
    }
}

fn is_webp(contents: &[u8]) -> bool {
    contents.starts_with(b"RIFF") && contents.get(8..12) == Some(b"WEBP".as_slice())
}

/// The limits on an upload, checked before the image is decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvatarLimits {
    /// The largest upload, in bytes.
    pub bytes: u64,
    /// The longest side, in pixels.
    pub dimension: u32,
    /// The largest number of pixels.
    pub pixels: u64,
}

impl AvatarLimits {
    /// Checks the size of the upload.
    ///
    /// # Errors
    ///
    /// Returns [`AvatarError::TooManyBytes`] above the byte limit.
    pub fn check_bytes(&self, length: usize) -> Result<(), AvatarError> {
        if u64::try_from(length).map_or(true, |length| length > self.bytes) {
            Err(AvatarError::TooManyBytes {
                max_bytes: self.bytes,
            })
        } else {
            Ok(())
        }
    }

    /// Checks the dimensions of the image, in the order of the PHP service: the minimum, the
    /// longest side, then the number of pixels.
    ///
    /// # Errors
    ///
    /// Returns the first limit that the image breaks.
    pub fn check_dimensions(&self, width: u32, height: u32) -> Result<(), AvatarError> {
        if width < MIN_DIMENSION || height < MIN_DIMENSION {
            return Err(AvatarError::TooSmall);
        }
        if width > self.dimension || height > self.dimension {
            return Err(AvatarError::TooLargeDimension {
                max_dimension: self.dimension,
            });
        }
        if u64::from(width).saturating_mul(u64::from(height)) > self.pixels {
            return Err(AvatarError::TooManyPixels {
                max_pixels: self.pixels,
            });
        }
        Ok(())
    }
}

/// Turns an upload into the stored avatar: a 512×512 WebP image without metadata.
///
/// The work is CPU-bound, so the caller runs it off the async executor.
pub trait AvatarProcessor: std::fmt::Debug + Send + Sync {
    /// Validates `contents` by its bytes and re-encodes it.
    ///
    /// # Errors
    ///
    /// Returns [`AvatarProcessingError::Invalid`] for an upload that breaks a rule and
    /// [`AvatarProcessingError::EncodingFailed`] when the result cannot be encoded.
    fn process(&self, contents: &[u8]) -> Result<Vec<u8>, AvatarProcessingError>;
}

/// Generates the key of a new avatar: 32 random hexadecimal characters and `.webp`.
#[must_use]
pub fn generate_key(ids: &dyn UuidGenerator) -> AvatarKey {
    AvatarKey::from_uuid(ids.generate())
}

#[cfg(test)]
mod tests;
