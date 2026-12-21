//! The HTTP client of the provider calls: a connect timeout, a total timeout and the retry rule of
//! the PHP service.
//!
//! The PHP client retries a call that could not connect and a call that got a 5xx answer, at most
//! `OAUTH_PROVIDER_HTTP_MAX_RETRIES` times, after `1 s * 2^retries` capped at 8 s. A call that ran
//! into the total timeout is not retried. The same client carries the token exchange of the
//! `oauth2` crate and the reads of the account.

use std::time::Duration;

use oauth2::http;
use oauth2::{HttpRequest, HttpResponse};
use serde_json::Value;

/// The longest wait between two attempts.
const MAX_RETRY_DELAY: Duration = Duration::from_secs(8);

/// The longest answer of a provider that is read: 1 MiB.
const MAX_BODY_BYTES: usize = 1024 * 1024;

/// The user agent of the calls; GitHub refuses a call without one.
const USER_AGENT: &str = "VilnaCRM-user-service";

/// A call to a provider failed. The text never names the URL, which may carry a client id.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProviderHttpError {
    /// The call could not be sent, or its answer could not be read.
    #[error("the provider call failed: {0}")]
    Transport(String),
    /// The request cannot be repeated.
    #[error("the provider request cannot be repeated")]
    InvalidRequest,
    /// The provider answered with a status that is not a success.
    #[error("the provider answered with status {0}")]
    Status(u16),
    /// The answer is not a JSON document, it is an error document, or it is longer than 1 MiB.
    #[error("the provider answered with an unusable document")]
    Document,
}

/// How the provider calls are timed and retried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpBudget {
    /// How long opening a connection may take.
    pub connect_timeout: Duration,
    /// How long a call may take in total.
    pub timeout: Duration,
    /// How many times a call is repeated after a connect failure or a 5xx answer.
    pub max_retries: u32,
    /// The wait before the first repeat; it doubles with each repeat up to 8 s.
    pub retry_base_delay: Duration,
}

impl Default for HttpBudget {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_millis(1500),
            timeout: Duration::from_secs(5),
            max_retries: 1,
            retry_base_delay: Duration::from_secs(1),
        }
    }
}

/// The client of the provider calls.
#[derive(Debug, Clone)]
pub struct ProviderHttp {
    client: reqwest::Client,
    budget: HttpBudget,
}

impl ProviderHttp {
    /// A client with `budget`.
    ///
    /// # Errors
    ///
    /// [`ProviderHttpError::Transport`] when the TLS backend cannot be set up.
    pub fn new(budget: HttpBudget) -> Result<Self, ProviderHttpError> {
        let client = reqwest::Client::builder()
            .connect_timeout(budget.connect_timeout)
            .timeout(budget.timeout)
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self { client, budget })
    }

    /// Sends the request of the `oauth2` crate and answers what the provider answered, whatever
    /// the status: the crate reads the error documents itself.
    ///
    /// # Errors
    ///
    /// [`ProviderHttpError::Transport`] when the call fails after its retries.
    pub async fn send(&self, request: HttpRequest) -> Result<HttpResponse, ProviderHttpError> {
        let request = reqwest::Request::try_from(request)?;
        let response = self.send_with_retries(request).await?;
        into_http(response).await
    }

    /// Reads a JSON document with `GET`; `bearer` is the access token of an `Authorization`
    /// header.
    ///
    /// # Errors
    ///
    /// [`ProviderHttpError::Status`] for a status that is not a success,
    /// [`ProviderHttpError::Document`] for an answer that is not a JSON document or that carries an
    /// `error` member, [`ProviderHttpError::Transport`] for a failed call.
    pub async fn get_json(
        &self,
        url: &str,
        bearer: Option<&str>,
    ) -> Result<Value, ProviderHttpError> {
        let mut request = self
            .client
            .get(url)
            .header(http::header::ACCEPT, "application/json");
        if let Some(token) = bearer {
            request = request.bearer_auth(token);
        }
        let request = request.build()?;
        let response = self.send_with_retries(request).await?;
        let status = response.status();
        if !status.is_success() {
            return Err(ProviderHttpError::Status(status.as_u16()));
        }
        let body = read_capped(response).await?;
        let document: Value =
            serde_json::from_slice(&body).map_err(|_invalid| ProviderHttpError::Document)?;
        if document.get("error").is_some() {
            return Err(ProviderHttpError::Document);
        }
        Ok(document)
    }

    async fn send_with_retries(
        &self,
        request: reqwest::Request,
    ) -> Result<reqwest::Response, ProviderHttpError> {
        let mut retries = 0_u32;
        loop {
            let attempt = request
                .try_clone()
                .ok_or(ProviderHttpError::InvalidRequest)?;
            let outcome = self.client.execute(attempt).await;
            let retry = retries < self.budget.max_retries && should_retry(&outcome);
            if !retry {
                return Ok(outcome?);
            }
            tokio::time::sleep(self.delay(retries)).await;
            retries = retries.saturating_add(1);
        }
    }

    /// `base * 2^retries`, at most 8 s.
    fn delay(&self, retries: u32) -> Duration {
        self.budget
            .retry_base_delay
            .saturating_mul(2_u32.saturating_pow(retries))
            .min(MAX_RETRY_DELAY)
    }
}

/// The PHP retry decider: a connect failure or a 5xx answer.
fn should_retry(outcome: &Result<reqwest::Response, reqwest::Error>) -> bool {
    match outcome {
        Ok(response) => response.status().is_server_error(),
        Err(error) => error.is_connect(),
    }
}

impl From<reqwest::Error> for ProviderHttpError {
    /// The kind of the failure, never its text: the text of a `reqwest` error names the URL.
    fn from(error: reqwest::Error) -> Self {
        let kind = if error.is_timeout() {
            "timeout"
        } else if error.is_connect() {
            "connect"
        } else {
            "other"
        };
        Self::Transport(kind.to_owned())
    }
}

/// The body of `response`, at most [`MAX_BODY_BYTES`] long: a provider (or whoever answers in its
/// name) cannot make the service buffer an unbounded document. The announced length is checked
/// first, then the chunks as they arrive, because the announced length may be absent or a lie.
async fn read_capped(mut response: reqwest::Response) -> Result<Vec<u8>, ProviderHttpError> {
    let announced_too_long = response.content_length().is_some_and(|length| {
        usize::try_from(length).map_or(true, |length| length > MAX_BODY_BYTES)
    });
    if announced_too_long {
        return Err(ProviderHttpError::Document);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len().saturating_add(chunk.len()) > MAX_BODY_BYTES {
            return Err(ProviderHttpError::Document);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn into_http(response: reqwest::Response) -> Result<HttpResponse, ProviderHttpError> {
    let status = response.status();
    let headers = response.headers().clone();
    let body = read_capped(response).await?;
    let mut answer = http::Response::new(body);
    *answer.status_mut() = status;
    *answer.headers_mut() = headers;
    Ok(answer)
}

#[cfg(test)]
mod tests;
