//! Application identity: the secret, the public base URLs and the CORS origin rule.

use super::catalogue::{Fallback, group};
use super::read::{self, Secret};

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
        commit_sha: String = "COMMIT_SHA" "commit-sha", Fallback::Value(""), read::commit_sha,
            "Commit that the image was built from, which `/version.json` answers; the build sets it";
    }
}
