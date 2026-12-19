//! Social sign-in: the OAuth clients of the four providers and the provider HTTP budget.

use std::time::Duration;

use super::catalogue::{Fallback, group};
use super::read::{self, Secret};

group! {
    /// The arguments of the social sign-in group.
    SocialArgs, SocialSettings, SOCIAL {
        github_client_id: String = "OAUTH_GITHUB_CLIENT_ID" "oauth-github-client-id", Fallback::Value(""), read::text,
            "Client id of the Github OAuth application; the provider is off when empty";
        github_client_secret: Secret = "OAUTH_GITHUB_CLIENT_SECRET" "oauth-github-client-secret", Fallback::Value(""), read::secret,
            "Client secret of the Github OAuth application";
        github_redirect_uri: String = "OAUTH_GITHUB_REDIRECT_URI" "oauth-github-redirect-uri", Fallback::Value(""), read::text,
            "Redirect URI registered with GitHub; `API_BASE_URL/api/auth/social/github/callback` when empty";
        google_client_id: String = "OAUTH_GOOGLE_CLIENT_ID" "oauth-google-client-id", Fallback::Value(""), read::text,
            "Client id of the Google OAuth application; the provider is off when empty";
        google_client_secret: Secret = "OAUTH_GOOGLE_CLIENT_SECRET" "oauth-google-client-secret", Fallback::Value(""), read::secret,
            "Client secret of the Google OAuth application";
        google_redirect_uri: String = "OAUTH_GOOGLE_REDIRECT_URI" "oauth-google-redirect-uri", Fallback::Value(""), read::text,
            "Redirect URI registered with Google; `API_BASE_URL/api/auth/social/google/callback` when empty";
        facebook_client_id: String = "OAUTH_FACEBOOK_CLIENT_ID" "oauth-facebook-client-id", Fallback::Value(""), read::text,
            "Client id of the Facebook OAuth application; the provider is off when empty";
        facebook_client_secret: Secret = "OAUTH_FACEBOOK_CLIENT_SECRET" "oauth-facebook-client-secret", Fallback::Value(""), read::secret,
            "Client secret of the Facebook OAuth application";
        facebook_redirect_uri: String = "OAUTH_FACEBOOK_REDIRECT_URI" "oauth-facebook-redirect-uri", Fallback::Value(""), read::text,
            "Redirect URI registered with Facebook; `API_BASE_URL/api/auth/social/facebook/callback` when empty";
        twitter_client_id: String = "OAUTH_TWITTER_CLIENT_ID" "oauth-twitter-client-id", Fallback::Value(""), read::text,
            "Client id of the Twitter OAuth application; the provider is off when empty";
        twitter_client_secret: Secret = "OAUTH_TWITTER_CLIENT_SECRET" "oauth-twitter-client-secret", Fallback::Value(""), read::secret,
            "Client secret of the Twitter OAuth application";
        twitter_redirect_uri: String = "OAUTH_TWITTER_REDIRECT_URI" "oauth-twitter-redirect-uri", Fallback::Value(""), read::text,
            "Redirect URI registered with Twitter; `API_BASE_URL/api/auth/social/twitter/callback` when empty";
        facebook_graph_api_version: String = "OAUTH_FACEBOOK_GRAPH_API_VERSION" "oauth-facebook-graph-api-version", Fallback::Value("v19.0"), read::non_empty,
            "Version of the Facebook Graph API";
        provider_connect_timeout: Duration = "OAUTH_PROVIDER_HTTP_CONNECT_TIMEOUT_MS" "oauth-provider-http-connect-timeout-ms", Fallback::Value("1500"), read::millis(1..=60_000),
            "Milliseconds to open a connection to a provider";
        provider_max_retries: u32 = "OAUTH_PROVIDER_HTTP_MAX_RETRIES" "oauth-provider-http-max-retries", Fallback::Value("1"), read::int(0..=5),
            "Retries of a failed provider call";
        provider_timeout: Duration = "OAUTH_PROVIDER_HTTP_TIMEOUT_MS" "oauth-provider-http-timeout-ms", Fallback::Value("5000"), read::millis(1..=120_000),
            "Milliseconds a provider call may take";
        provider_base_url: Option<String> = "OAUTH_PROVIDER_BASE_URL" "oauth-provider-base-url", Fallback::Value(""), read::optional_http_url,
            "Base URL of a stand-in for the four providers (`/<provider>/token`, `/<provider>/userinfo` and, for GitHub, `/<provider>/emails`); empty talks to the real providers; refused in prod";
        link_redirect_path: String = "OAUTH_SOCIAL_LINK_REDIRECT_PATH" "oauth-social-link-redirect-path", Fallback::Value("/settings/social-networks"), read::path,
            "Frontend path that a social account linking returns to";
    }
}

impl SocialSettings {
    /// Fills the redirect URI of every provider that left it empty from the public base URL.
    pub(super) fn with_redirect_defaults(mut self, api_base_url: &str) -> Self {
        let base = api_base_url.trim_end_matches('/');
        for (uri, provider) in [
            (&mut self.github_redirect_uri, "github"),
            (&mut self.google_redirect_uri, "google"),
            (&mut self.facebook_redirect_uri, "facebook"),
            (&mut self.twitter_redirect_uri, "twitter"),
        ] {
            if uri.is_empty() {
                *uri = format!("{base}/api/auth/social/{provider}/callback");
            }
        }
        self
    }
}
