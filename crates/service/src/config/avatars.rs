//! Avatars: where they are stored and the limits of an upload.

use super::catalogue::{Fallback, group};
use super::read::{self, Secret};

group! {
    /// The arguments of the avatar group.
    AvatarsArgs, AvatarsSettings, AVATARS {
        storage_driver: String = "AVATAR_STORAGE_DRIVER" "avatar-storage-driver", Fallback::Value("s3"), read::one_of(&["s3", "local"]),
            "Where avatars are stored: s3 (an S3-compatible object store) or local (a directory)";
        s3_bucket: String = "AVATAR_S3_BUCKET" "avatar-s3-bucket", Fallback::Value(""), read::text,
            "Bucket of the object store";
        s3_region: String = "AVATAR_S3_REGION" "avatar-s3-region", Fallback::Value("eu-central-1"), read::non_empty,
            "Region of the object store";
        s3_endpoint: Option<String> = "AVATAR_S3_ENDPOINT" "avatar-s3-endpoint", Fallback::Value(""), read::optional_http_url,
            "Endpoint of the object store; the regional endpoint when empty";
        s3_use_path_style: bool = "AVATAR_S3_USE_PATH_STYLE" "avatar-s3-use-path-style", Fallback::Value("false"), read::flag,
            "Whether bucket names go in the path instead of the host";
        s3_prefix: String = "AVATAR_S3_PREFIX" "avatar-s3-prefix", Fallback::Value("avatars/"), read::text,
            "Key prefix of every avatar";
        s3_access_key_id: String = "AVATAR_S3_ACCESS_KEY_ID" "avatar-s3-access-key-id", Fallback::Value(""), read::text,
            "Access key id of the object store";
        s3_secret_access_key: Secret = "AVATAR_S3_SECRET_ACCESS_KEY" "avatar-s3-secret-access-key", Fallback::Value(""), read::secret,
            "Secret access key of the object store";
        storage_path: String = "AVATAR_STORAGE_PATH" "avatar-storage-path", Fallback::Value("/srv/app/var/avatars"), read::non_empty,
            "Directory of the local driver";
        public_base_url: String = "AVATAR_PUBLIC_BASE_URL" "avatar-public-base-url", Fallback::Value("https://cdn.example.com"), read::http_url,
            "Public base URL that an avatar is served from";
        max_bytes: u64 = "AVATAR_MAX_BYTES" "avatar-max-bytes", Fallback::Value("2097152"), read::int(1..=104_857_600),
            "Largest upload in bytes";
        max_dimension: u32 = "AVATAR_MAX_DIMENSION" "avatar-max-dimension", Fallback::Value("4096"), read::int(1..=65_535),
            "Largest width or height of an upload in pixels";
        max_pixels: u64 = "AVATAR_MAX_PIXELS" "avatar-max-pixels", Fallback::Value("16000000"), read::int(1..=1_000_000_000),
            "Largest number of pixels of an upload";
    }
}
