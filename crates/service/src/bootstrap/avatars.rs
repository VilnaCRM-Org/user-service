//! The ports of the avatars: the object store of the configured driver and the image pipeline with
//! the limits of the configuration.

use std::sync::Arc;
use std::time::Duration;

use shared_domain::port::storage::{ObjectStore, StorageError};
use shared_infrastructure::storage::{ObjectStorage, S3Settings, StorageSettings};
use user_domain::avatar::{AvatarLimits, AvatarProcessor};
use user_infrastructure::avatar::ImageAvatarProcessor;

use crate::config::Config;
use crate::config::avatars::AvatarsSettings;

/// The driver whose avatars are served by this service: the local filesystem.
const LOCAL: &str = "local";

/// What the avatar use cases need.
#[derive(Debug, Clone)]
pub struct AvatarPorts {
    /// Keeps the images.
    pub store: Arc<dyn ObjectStore>,
    /// Turns an upload into the stored image.
    pub processor: Arc<dyn AvatarProcessor>,
    /// Whether this service serves the images itself: the local driver does, a bucket has a CDN.
    pub serves_itself: bool,
}

impl AvatarPorts {
    /// The ports over `store`, with the limits and the driver of `config`.
    #[must_use]
    pub fn unconnected(config: &Config, store: Arc<dyn ObjectStore>) -> Self {
        Self {
            store,
            processor: Arc::new(ImageAvatarProcessor::new(limits(&config.avatars))),
            serves_itself: config.avatars.storage_driver == LOCAL,
        }
    }

    /// The ports of the driver in `config`.
    ///
    /// # Errors
    ///
    /// [`StorageError`] when the bucket settings are unusable or the directory cannot be created.
    pub fn connect(config: &Config) -> Result<Self, StorageError> {
        let store = ObjectStorage::new(&settings(config))?;
        Ok(Self::unconnected(config, Arc::new(store)))
    }
}

/// The limits of an upload.
const fn limits(avatars: &AvatarsSettings) -> AvatarLimits {
    AvatarLimits {
        bytes: avatars.max_bytes,
        dimension: avatars.max_dimension,
        pixels: avatars.max_pixels,
    }
}

/// The driver and its settings.
fn settings(config: &Config) -> StorageSettings {
    storage_settings(&config.avatars, config.request_timeout)
}

/// The driver of `avatars`, with `timeout` for each request to a bucket.
#[must_use]
pub fn storage_settings(avatars: &AvatarsSettings, timeout: Duration) -> StorageSettings {
    if avatars.storage_driver == LOCAL {
        StorageSettings::Local {
            directory: avatars.storage_path.clone().into(),
        }
    } else {
        StorageSettings::S3(S3Settings {
            endpoint: avatars.s3_endpoint.clone(),
            region: avatars.s3_region.clone(),
            bucket: avatars.s3_bucket.clone(),
            access_key_id: avatars.s3_access_key_id.clone(),
            secret_access_key: avatars.s3_secret_access_key.expose().to_owned(),
            path_style: avatars.s3_use_path_style,
            prefix: avatars.s3_prefix.clone(),
            timeout,
        })
    }
}

#[cfg(test)]
mod tests;
