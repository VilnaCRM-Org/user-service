//! The reading of the account documents of the four providers.
//!
//! Each function turns what a provider answered into the normalised [`SocialProfile`]. An answer
//! that lacks the identifier of the account is unusable ([`SocialFlowError::ProviderUnavailable`]).
//! A name that is missing is the empty string, as in the PHP service.

use serde_json::Value;
use user_domain::social::{SocialFlowError, SocialProfile, SocialProvider};

/// The identifier of the account in the document of the resource owner.
///
/// # Errors
///
/// [`SocialFlowError::ProviderUnavailable`] when the document has no identifier.
pub(super) fn provider_id(
    provider: SocialProvider,
    owner: &Value,
) -> Result<String, SocialFlowError> {
    let id = match provider {
        SocialProvider::Google => owner.get("sub"),
        SocialProvider::Twitter => owner.get("data").and_then(|data| data.get("id")),
        SocialProvider::Github | SocialProvider::Facebook => owner.get("id"),
    };
    id.and_then(text_of)
        .ok_or(SocialFlowError::ProviderUnavailable)
}

/// The identifier as text: a string as it is, an integer as its digits.
fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => number
            .as_i64()
            .map(|integer| integer.to_string())
            .or_else(|| number.as_u64().map(|integer| integer.to_string())),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

fn string_of(owner: &Value, key: &str) -> Option<String> {
    owner.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// Google: the address counts only when `email_verified` is the JSON boolean `true`.
///
/// # Errors
///
/// [`SocialFlowError::UnverifiedProviderEmail`] without a verified address,
/// [`SocialFlowError::ProviderUnavailable`] without an identifier.
pub(super) fn google_profile(owner: &Value) -> Result<SocialProfile, SocialFlowError> {
    let provider_id = provider_id(SocialProvider::Google, owner)?;
    let verified = owner.get("email_verified") == Some(&Value::Bool(true));
    let email = string_of(owner, "email")
        .filter(|_| verified)
        .ok_or(SocialFlowError::UnverifiedProviderEmail)?;
    Ok(SocialProfile {
        provider_id,
        email,
        name: string_of(owner, "name").unwrap_or_default(),
        email_verified: true,
    })
}

/// GitHub: the address is the primary one among the verified addresses of `/user/emails`; the name
/// is the name, else the login.
///
/// # Errors
///
/// [`SocialFlowError::UnverifiedProviderEmail`] when no address is both primary and verified,
/// [`SocialFlowError::ProviderUnavailable`] without an identifier.
pub(super) fn github_profile(
    owner: &Value,
    emails: &Value,
) -> Result<SocialProfile, SocialFlowError> {
    let provider_id = provider_id(SocialProvider::Github, owner)?;
    let email = verified_primary(emails).ok_or(SocialFlowError::UnverifiedProviderEmail)?;
    Ok(SocialProfile {
        provider_id,
        email,
        name: string_of(owner, "name")
            .or_else(|| string_of(owner, "login"))
            .unwrap_or_default(),
        email_verified: true,
    })
}

fn verified_primary(emails: &Value) -> Option<String> {
    emails.as_array()?.iter().find_map(|entry| {
        let flag = |key: &str| entry.get(key) == Some(&Value::Bool(true));
        if flag("primary") && flag("verified") {
            string_of(entry, "email")
        } else {
            None
        }
    })
}

/// Facebook: it exposes no verification field and never proves that the user owns the mailbox, so
/// the address is returned marked unverified.
///
/// # Errors
///
/// [`SocialFlowError::EmailUnavailable`] without an address,
/// [`SocialFlowError::ProviderUnavailable`] without an identifier.
pub(super) fn facebook_profile(owner: &Value) -> Result<SocialProfile, SocialFlowError> {
    let provider_id = provider_id(SocialProvider::Facebook, owner)?;
    let email = string_of(owner, "email").ok_or(SocialFlowError::EmailUnavailable)?;
    Ok(SocialProfile {
        provider_id,
        email,
        name: string_of(owner, "name").unwrap_or_default(),
        email_verified: false,
    })
}

/// Twitter: the document is wrapped in `data`; the address is `confirmed_email` and is never
/// trusted; the name is the name, else the username.
///
/// # Errors
///
/// [`SocialFlowError::EmailUnavailable`] without an address,
/// [`SocialFlowError::ProviderUnavailable`] without an identifier.
pub(super) fn twitter_profile(owner: &Value) -> Result<SocialProfile, SocialFlowError> {
    let provider_id = provider_id(SocialProvider::Twitter, owner)?;
    let data = owner.get("data").unwrap_or(owner);
    let email = string_of(data, "confirmed_email").ok_or(SocialFlowError::EmailUnavailable)?;
    Ok(SocialProfile {
        provider_id,
        email,
        name: string_of(data, "name")
            .or_else(|| string_of(data, "username"))
            .unwrap_or_default(),
        email_verified: false,
    })
}

#[cfg(test)]
mod tests;
