//! The object-store adapter of the avatars.
//!
//! An S3-compatible bucket (Cloudflare R2 in production, `MinIO` locally) or a directory of the local
//! filesystem, both through `object_store` and neither through an AWS crate.
//!
//! A put to the bucket carries the headers an avatar is served with: `image/webp` (the content type
//! the caller names), `public, max-age=86400, immutable` and `inline; filename="avatar.webp"`. The
//! local driver stores the bytes only; a read of it names the content type from the key.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use object_store::aws::AmazonS3Builder;
use object_store::local::LocalFileSystem;
use object_store::path::Path;
use object_store::{
    Attribute, Attributes, ClientOptions, GetResult, ObjectStore as BackingStore,
    ObjectStoreExt as _, PutOptions, PutPayload, RetryConfig,
};
use shared_domain::port::storage::{ObjectStore, StorageError, StoredObject};

/// What a browser may do with a stored avatar: cache it for a day, never revalidate it.
const CACHE_CONTROL: &str = "public, max-age=86400, immutable";

/// The way a browser shows a stored avatar.
const CONTENT_DISPOSITION: &str = "inline; filename=\"avatar.webp\"";

/// The content type of a read from the local driver, which stores none.
const LOCAL_CONTENT_TYPE: &str = "image/webp";

/// The content type of an object that carries none and is not a `.webp` key.
const FALLBACK_CONTENT_TYPE: &str = "application/octet-stream";

/// How often a failed request to the bucket is tried again.
const MAX_RETRIES: usize = 2;

/// Where and how to reach the bucket.
#[derive(Clone)]
pub struct S3Settings {
    /// The endpoint (`http://minio:9000`, the R2 endpoint of the account); the regional AWS endpoint
    /// when empty.
    pub endpoint: Option<String>,
    /// The region (`auto` for R2).
    pub region: String,
    /// The bucket.
    pub bucket: String,
    /// The access key id.
    pub access_key_id: String,
    /// The secret access key.
    pub secret_access_key: String,
    /// Whether the bucket name goes in the path instead of the host.
    pub path_style: bool,
    /// The prefix of every key; empty for none.
    pub prefix: String,
    /// The longest a request and a connection may take.
    pub timeout: Duration,
}

impl std::fmt::Debug for S3Settings {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("S3Settings")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("path_style", &self.path_style)
            .field("prefix", &self.prefix)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// The driver of the avatar store (`AVATAR_STORAGE_DRIVER`).
#[derive(Debug, Clone)]
pub enum StorageSettings {
    /// An S3-compatible bucket.
    S3(S3Settings),
    /// A directory of the local filesystem.
    Local {
        /// The directory; it is created when missing.
        directory: PathBuf,
    },
}

/// The avatar store.
#[derive(Debug)]
pub struct ObjectStorage {
    backing: Arc<dyn BackingStore>,
    prefix: String,
    bucket: bool,
}

impl ObjectStorage {
    /// The store of the driver in `settings`.
    ///
    /// # Errors
    ///
    /// [`StorageError`] when the bucket settings are unusable or the directory cannot be created.
    pub fn new(settings: &StorageSettings) -> Result<Self, StorageError> {
        match settings {
            StorageSettings::S3(s3) => Self::s3(s3),
            StorageSettings::Local { directory } => Self::local(directory),
        }
    }

    fn s3(settings: &S3Settings) -> Result<Self, StorageError> {
        let mut builder = AmazonS3Builder::new()
            .with_bucket_name(&settings.bucket)
            .with_region(&settings.region)
            .with_access_key_id(&settings.access_key_id)
            .with_secret_access_key(&settings.secret_access_key)
            .with_virtual_hosted_style_request(!settings.path_style)
            .with_client_options(
                ClientOptions::new()
                    .with_timeout(settings.timeout)
                    .with_connect_timeout(settings.timeout),
            )
            .with_retry(RetryConfig {
                max_retries: MAX_RETRIES,
                retry_timeout: settings.timeout,
                ..RetryConfig::default()
            });
        if let Some(endpoint) = settings.endpoint.as_deref().filter(|url| !url.is_empty()) {
            builder = builder
                .with_endpoint(endpoint)
                .with_allow_http(endpoint.starts_with("http://"));
        }
        let backing = builder.build().map_err(failure)?;
        Ok(Self {
            backing: Arc::new(backing),
            prefix: settings.prefix.clone(),
            bucket: true,
        })
    }

    fn local(directory: &std::path::Path) -> Result<Self, StorageError> {
        std::fs::create_dir_all(directory).map_err(failure)?;
        let backing = LocalFileSystem::new_with_prefix(directory).map_err(failure)?;
        Ok(Self {
            backing: Arc::new(backing),
            prefix: String::new(),
            bucket: false,
        })
    }

    /// The location of `key` under the prefix.
    fn location(&self, key: &str) -> Path {
        Path::from(format!("{}{key}", self.prefix))
    }

    /// The options of a put: the headers of a served avatar for the bucket, none for the directory.
    fn put_options(&self, content_type: &str) -> PutOptions {
        if !self.bucket {
            return PutOptions::default();
        }
        let mut attributes = Attributes::new();
        attributes.insert(Attribute::ContentType, content_type.to_owned().into());
        attributes.insert(Attribute::CacheControl, CACHE_CONTROL.into());
        attributes.insert(Attribute::ContentDisposition, CONTENT_DISPOSITION.into());
        PutOptions {
            attributes,
            ..PutOptions::default()
        }
    }

    async fn store(
        &self,
        key: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(), StorageError> {
        self.backing
            .put_opts(
                &self.location(key),
                PutPayload::from(bytes),
                self.put_options(content_type),
            )
            .await
            .map_err(failure)?;
        Ok(())
    }

    async fn fetch(&self, key: &str) -> Result<Option<StoredObject>, StorageError> {
        match self.backing.get(&self.location(key)).await {
            Ok(result) => Ok(Some(self.read(key, result).await?)),
            Err(object_store::Error::NotFound { .. }) => Ok(None),
            Err(error) => Err(failure(error)),
        }
    }

    async fn read(&self, key: &str, result: GetResult) -> Result<StoredObject, StorageError> {
        let content_type = result
            .attributes
            .get(&Attribute::ContentType)
            .map_or_else(|| content_type_of(key), |value| value.as_ref().to_owned());
        let bytes = result.bytes().await.map_err(failure)?.to_vec();
        Ok(StoredObject {
            bytes,
            content_type,
        })
    }

    async fn remove(&self, key: &str) -> Result<(), StorageError> {
        match self.backing.delete(&self.location(key)).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(error) => Err(failure(error)),
        }
    }
}

/// The content type of an object that stored none: the directory driver's `.webp` files and
/// whatever else.
fn content_type_of(key: &str) -> String {
    let known = std::path::Path::new(key)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("webp"));
    String::from(if known {
        LOCAL_CONTENT_TYPE
    } else {
        FALLBACK_CONTENT_TYPE
    })
}

fn failure(error: impl std::error::Error + Send + Sync + 'static) -> StorageError {
    StorageError(Box::new(error))
}

#[async_trait::async_trait]
impl ObjectStore for ObjectStorage {
    async fn put(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), StorageError> {
        self.store(key, bytes, content_type).await
    }

    async fn get(&self, key: &str) -> Result<Option<StoredObject>, StorageError> {
        self.fetch(key).await
    }

    async fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.remove(key).await
    }
}

#[cfg(test)]
mod tests;
