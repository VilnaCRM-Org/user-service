//! Application identity: the secret, the public base URLs and the CORS origin rule.

use super::catalogue::{Fallback, group};
use super::read::{self, Parsed, Secret};

group! {
    /// The arguments of the application group.
    AppArgs, AppSettings, APP {
        secret: Secret = "APP_SECRET" "app-secret", Fallback::Value(""), read::secret,
            "Application secret; a non-development value is required in prod";
        api_base_url: String = "API_BASE_URL" "api-base-url", Fallback::Value("https://localhost"), read::http_url,
            "Public base URL of this service, which the social sign-in callbacks are built on";
        frontend_base_url: String = "FRONTEND_BASE_URL" "frontend-base-url", Fallback::Value(""), read::text,
            "Origin of the frontend, which every link in a mail is built on; an https origin without a path, required in prod (dev and test fall back to `http://localhost:3000`)";
        cors_allow_origin: String = "CORS_ALLOW_ORIGIN" "cors-allow-origin", Fallback::Value("(?!)"), read::text,
            "Regular expression of the origins that CORS allows; the default matches nothing";
        privacy_policy_versions: Vec<String> = "PRIVACY_POLICY_VERSIONS" "privacy-policy-versions", Fallback::Value(""), privacy_versions,
            "Versions of the privacy text that a sign-up may accept, separated by commas; a sign-up that names another one is refused";
        commit_sha: String = "COMMIT_SHA" "commit-sha", Fallback::Value(""), read::commit_sha,
            "Commit that the image was built from, which `/version.json` answers; the build sets it";
    }
}

/// The longest version, the width of the column that stores it.
const MAX_VERSION: usize = 64;

/// The versions of the privacy text: letters, digits, `.`, `_` and `-`.
fn privacy_versions(value: &str) -> Parsed<Vec<String>> {
    let versions = read::list(value);
    let valid = |version: &String| {
        version.len() <= MAX_VERSION
            && version
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    };
    if versions.iter().all(valid) {
        Ok(versions)
    } else {
        Err("must be versions of up to 64 letters, digits, dots, underscores or hyphens, separated by commas".to_owned())
    }
}
