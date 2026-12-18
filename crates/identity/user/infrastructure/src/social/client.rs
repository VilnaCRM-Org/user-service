//! The client of one provider: the authorization URL, the token exchange of the `oauth2` crate and
//! the reading of the account.
//!
//! Every failure of a provider call is logged without the provider's own text and answers
//! [`SocialFlowError::ProviderUnavailable`], so no upstream message, URL or host name reaches a
//! client.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use oauth2::basic::BasicClient;
use oauth2::http::HeaderValue;
use oauth2::http::header::AUTHORIZATION;
use oauth2::{
    AsyncHttpClient, AuthType, AuthorizationCode, ClientId, ClientSecret, EndpointNotSet,
    EndpointSet, HttpRequest, HttpResponse, PkceCodeVerifier, RedirectUrl, RequestTokenError,
    TokenResponse as _, TokenUrl,
};
use serde_json::Value;
use sha2::Sha256;
use user_domain::social::{SocialFlowError, SocialProfile, SocialProvider, SocialProviderClient};

use super::account::{
    facebook_profile, github_profile, google_profile, provider_id, twitter_profile,
};
use super::http::{ProviderHttp, ProviderHttpError};
use super::urls::{Application, ProviderUrls, authorization_url};

/// The fields the PHP client asks the Facebook Graph API for.
const FACEBOOK_FIELDS: &str = "id,name,first_name,last_name,email,hometown,picture.type(large){url,is_silhouette},gender,age_range";

/// The OAuth application of the service at a provider.
#[derive(Clone, PartialEq, Eq)]
pub struct ProviderCredentials {
    /// The client id; empty when the provider is switched off.
    pub client_id: String,
    /// The client secret.
    pub client_secret: String,
    /// The redirect URI registered with the provider.
    pub redirect_uri: String,
}

impl std::fmt::Debug for ProviderCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderCredentials")
            .field("client_id", &self.client_id)
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

/// A provider could not be set up.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidProviderSettings {
    /// The token endpoint or the redirect URI is not a URL.
    #[error("the {0} endpoint or redirect URI is not a valid URL")]
    Url(SocialProvider),
    /// The Facebook Graph API version is not of the form `v19.0`.
    #[error("the Facebook Graph API version must look like v19.0")]
    GraphVersion,
    /// The HTTP client of the provider calls cannot be built.
    #[error("the HTTP client of the providers cannot be built")]
    HttpClient(#[from] ProviderHttpError),
}

type TokenClient =
    BasicClient<EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointSet>;

/// A provider reached over HTTP.
pub struct OAuthProviderClient {
    provider: SocialProvider,
    credentials: ProviderCredentials,
    urls: ProviderUrls,
    http: Arc<ProviderHttp>,
    oauth: TokenClient,
    /// Twitter wants the client credentials in a `Basic` header besides the body.
    basic: Option<HeaderValue>,
}

impl std::fmt::Debug for OAuthProviderClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthProviderClient")
            .field("provider", &self.provider)
            .field("credentials", &self.credentials)
            .field("urls", &self.urls)
            .finish_non_exhaustive()
    }
}

/// The redirect URI of the token client of a provider that has none.
const UNCONFIGURED_REDIRECT: &str = "http://localhost/";

impl OAuthProviderClient {
    /// The client of `provider` for the application of `credentials`, at `urls`.
    ///
    /// # Errors
    ///
    /// [`InvalidProviderSettings::Url`] when the token endpoint or the redirect URI is no URL.
    pub fn new(
        provider: SocialProvider,
        credentials: ProviderCredentials,
        urls: ProviderUrls,
        http: Arc<ProviderHttp>,
    ) -> Result<Self, InvalidProviderSettings> {
        let invalid = |_| InvalidProviderSettings::Url(provider);
        // An application that is not configured has no redirect URI; the client of the token
        // exchange gets a placeholder, the authorization URL keeps the empty parameter.
        let redirect = if credentials.redirect_uri.is_empty() {
            UNCONFIGURED_REDIRECT
        } else {
            credentials.redirect_uri.as_str()
        };
        let oauth = BasicClient::new(ClientId::new(credentials.client_id.clone()))
            .set_client_secret(ClientSecret::new(credentials.client_secret.clone()))
            .set_auth_type(AuthType::RequestBody)
            .set_token_uri(TokenUrl::new(urls.token.clone()).map_err(invalid)?)
            .set_redirect_uri(RedirectUrl::new(redirect.to_owned()).map_err(invalid)?);
        let basic = matches!(provider, SocialProvider::Twitter)
            .then(|| basic_header(&credentials))
            .flatten();
        Ok(Self {
            provider,
            credentials,
            urls,
            http,
            oauth,
            basic,
        })
    }

    async fn exchange(&self, code: &str, code_verifier: &str) -> Result<String, SocialFlowError> {
        let call = Transport {
            http: Arc::clone(&self.http),
            authorization: self.basic.clone(),
        };
        let token = self
            .oauth
            .exchange_code(AuthorizationCode::new(code.to_owned()))
            .set_pkce_verifier(PkceCodeVerifier::new(code_verifier.to_owned()))
            .request_async(&call)
            .await
            .map_err(|error| self.token_failed(&error))?;
        Ok(token.access_token().secret().clone())
    }

    fn token_failed<E>(
        &self,
        error: &RequestTokenError<E, oauth2::basic::BasicErrorResponse>,
    ) -> SocialFlowError
    where
        E: std::error::Error + 'static,
    {
        let kind = failure_kind(error);
        tracing::warn!(provider = %self.provider, kind, "the code exchange failed");
        SocialFlowError::ProviderUnavailable
    }

    /// The document of the account, read with the access token.
    async fn owner(&self, access_token: &str) -> Result<Value, SocialFlowError> {
        let (url, bearer) = if matches!(self.provider, SocialProvider::Facebook) {
            (self.facebook_owner_url(access_token)?, None)
        } else {
            (self.urls.userinfo.clone(), Some(access_token))
        };
        self.read(&url, bearer).await
    }

    async fn read(&self, url: &str, bearer: Option<&str>) -> Result<Value, SocialFlowError> {
        self.http.get_json(url, bearer).await.map_err(|error| {
            tracing::warn!(provider = %self.provider, %error, "reading the account failed");
            SocialFlowError::ProviderUnavailable
        })
    }

    /// The Graph API call: the token travels in the query with its `appsecret_proof`.
    fn facebook_owner_url(&self, access_token: &str) -> Result<String, SocialFlowError> {
        let mut url = url::Url::parse(&self.urls.userinfo)
            .map_err(|_invalid| SocialFlowError::ProviderUnavailable)?;
        url.query_pairs_mut()
            .append_pair("fields", FACEBOOK_FIELDS)
            .append_pair("access_token", access_token)
            .append_pair(
                "appsecret_proof",
                &app_secret_proof(&self.credentials.client_secret, access_token),
            );
        Ok(url.into())
    }

    async fn profile(&self, access_token: &str) -> Result<SocialProfile, SocialFlowError> {
        let owner = self.owner(access_token).await?;
        match self.provider {
            SocialProvider::Google => google_profile(&owner),
            SocialProvider::Facebook => facebook_profile(&owner),
            SocialProvider::Twitter => twitter_profile(&owner),
            SocialProvider::Github => {
                let url = self
                    .urls
                    .emails
                    .as_deref()
                    .ok_or(SocialFlowError::ProviderUnavailable)?;
                let emails = self.read(url, Some(access_token)).await?;
                github_profile(&owner, &emails)
            }
        }
    }

    async fn account_id(&self, access_token: &str) -> Result<String, SocialFlowError> {
        provider_id(self.provider, &self.owner(access_token).await?)
    }
}

/// The transport of the token request: the HTTP client, and the header Twitter wants besides the
/// credentials in the body.
struct Transport {
    http: Arc<ProviderHttp>,
    authorization: Option<HeaderValue>,
}

impl<'c> AsyncHttpClient<'c> for Transport {
    type Error = ProviderHttpError;
    type Future =
        Pin<Box<dyn Future<Output = Result<HttpResponse, ProviderHttpError>> + Send + 'c>>;

    fn call(&'c self, mut request: HttpRequest) -> Self::Future {
        if let Some(value) = &self.authorization {
            request.headers_mut().insert(AUTHORIZATION, value.clone());
        }
        let http = Arc::clone(&self.http);
        Box::pin(async move { http.send(request).await })
    }
}

/// `Basic base64(client_id:client_secret)`, as the PHP Twitter client sends it.
fn basic_header(credentials: &ProviderCredentials) -> Option<HeaderValue> {
    let token = STANDARD.encode(format!(
        "{}:{}",
        credentials.client_id, credentials.client_secret
    ));
    HeaderValue::from_str(&format!("Basic {token}")).ok()
}

/// The kind of a failed code exchange; the text of the failure itself is never logged.
const fn failure_kind<E>(
    error: &RequestTokenError<E, oauth2::basic::BasicErrorResponse>,
) -> &'static str
where
    E: std::error::Error + 'static,
{
    match error {
        RequestTokenError::ServerResponse(_) => "server response",
        RequestTokenError::Request(_) => "request",
        RequestTokenError::Parse(..) => "parse",
        RequestTokenError::Other(_) => "other",
    }
}

/// The HMAC-SHA256 of the access token under the app secret, in lower-case hexadecimal.
fn app_secret_proof(app_secret: &str, access_token: &str) -> String {
    Hmac::<Sha256>::new_from_slice(app_secret.as_bytes())
        .into_iter()
        .flat_map(|mut mac| {
            mac.update(access_token.as_bytes());
            mac.finalize().into_bytes().to_vec()
        })
        .flat_map(|byte| [byte >> 4, byte & 0x0f])
        .filter_map(|nibble| char::from_digit(u32::from(nibble), 16))
        .collect()
}

#[async_trait]
impl SocialProviderClient for OAuthProviderClient {
    fn provider(&self) -> SocialProvider {
        self.provider
    }

    fn authorization_url(&self, state: &str, code_challenge: &str) -> String {
        authorization_url(
            self.provider,
            &self.urls.authorization,
            Application {
                client_id: &self.credentials.client_id,
                redirect_uri: &self.credentials.redirect_uri,
            },
            state,
            code_challenge,
        )
    }

    async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
    ) -> Result<String, SocialFlowError> {
        self.exchange(code, code_verifier).await
    }

    async fn fetch_profile(&self, access_token: &str) -> Result<SocialProfile, SocialFlowError> {
        self.profile(access_token).await
    }

    async fn fetch_provider_id(&self, access_token: &str) -> Result<String, SocialFlowError> {
        self.account_id(access_token).await
    }
}

#[cfg(test)]
mod tests;
