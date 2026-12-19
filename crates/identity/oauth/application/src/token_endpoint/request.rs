//! The request of the token endpoint: the parameters of a form or JSON body and the `Basic`
//! credentials of the `Authorization` header, read as League reads the PSR-7 request.

use std::collections::HashMap;

use serde_json::Value;
use shared_application::rate_limit::text::{base64_decode, form_pairs};

use super::error::OAuthError;

/// The value of a parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parameter {
    /// A scalar as PHP reads it: every form value, a JSON string, number or boolean.
    Text(String),
    /// Anything else (a JSON array or object, a form array): present, but no scalar.
    Other,
}

/// The parameters and the credentials of one request to the token endpoint.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenRequest {
    parameters: HashMap<String, Parameter>,
    basic: Option<(String, String)>,
}

impl TokenRequest {
    /// Reads the request: a body whose content type names JSON is a JSON object, any other body
    /// is a URL-encoded form; a body that is neither has no parameters. `authorization` is the
    /// `Authorization` header.
    #[must_use]
    pub fn parse(content_type: Option<&str>, body: &[u8], authorization: Option<&str>) -> Self {
        let text = String::from_utf8_lossy(body);
        let is_json = content_type.is_some_and(|value| value.to_ascii_lowercase().contains("json"));
        let parameters = if is_json {
            json_parameters(&text)
        } else {
            form_parameters(&text)
        };
        Self {
            parameters,
            basic: authorization.and_then(basic_credentials),
        }
    }

    /// The parameter `name`; a JSON `null` is absent.
    #[must_use]
    pub fn parameter(&self, name: &str) -> Option<&Parameter> {
        self.parameters.get(name)
    }

    /// The text of the parameter `name`: `None` when it is absent.
    ///
    /// # Errors
    ///
    /// Returns `invalid_request` for `name` when the parameter is there but is no text.
    pub fn text(&self, name: &str) -> Result<Option<&str>, OAuthError> {
        match self.parameter(name) {
            None => Ok(None),
            Some(Parameter::Text(text)) => Ok(Some(text)),
            Some(Parameter::Other) => Err(OAuthError::invalid_request(name)),
        }
    }

    /// The value of `name` as League's `parseParam` reads it: trimmed, and `None` when it is
    /// absent or blank.
    ///
    /// # Errors
    ///
    /// Returns `invalid_request` for `name` when the parameter is an array or an object.
    pub fn trimmed(&self, name: &str) -> Result<Option<&str>, OAuthError> {
        Ok(self
            .text(name)?
            .map(str::trim)
            .filter(|text| !text.is_empty()))
    }

    /// The `grant_type`, when it is a text.
    #[must_use]
    pub fn grant_type(&self) -> Option<&str> {
        match self.parameter("grant_type") {
            Some(Parameter::Text(text)) => Some(text),
            Some(Parameter::Other) | None => None,
        }
    }

    /// The user and the password of a well-formed `Basic` header.
    #[must_use]
    pub fn basic_credentials(&self) -> Option<(&str, &str)> {
        self.basic
            .as_ref()
            .map(|(user, password)| (user.as_str(), password.as_str()))
    }
}

fn json_parameters(text: &str) -> HashMap<String, Parameter> {
    let Ok(Value::Object(members)) = serde_json::from_str::<Value>(text.trim()) else {
        return HashMap::new();
    };
    members
        .into_iter()
        .filter_map(|(name, value)| match value {
            Value::Null => None,
            Value::String(text) => Some((name, Parameter::Text(text))),
            Value::Bool(flag) => Some((
                name,
                Parameter::Text(if flag { "1" } else { "" }.to_owned()),
            )),
            Value::Number(number) => Some((name, Parameter::Text(php_number(&number)))),
            Value::Array(_) | Value::Object(_) => Some((name, Parameter::Other)),
        })
        .collect()
}

/// A number as PHP's string cast writes it: a whole float has no fraction.
fn php_number(number: &serde_json::Number) -> String {
    match number.as_f64() {
        Some(float) if number.is_f64() && float.fract() == 0.0 && float.abs() < 1e15 => {
            format!("{float:.0}")
        }
        _ => number.to_string(),
    }
}

/// The pairs of the form; the last of a repeated name wins and `name[...]` is an array.
fn form_parameters(text: &str) -> HashMap<String, Parameter> {
    form_pairs(text.trim())
        .into_iter()
        .map(|(name, value)| match name.split_once('[') {
            Some((base, _)) => (base.to_owned(), Parameter::Other),
            None => (name, Parameter::Text(value)),
        })
        .collect()
}

/// `Basic <base64(user:password)>`: the scheme in any case, a strict base64 text with a colon.
fn basic_credentials(header: &str) -> Option<(String, String)> {
    let scheme = header.get(..6)?;
    if !scheme.eq_ignore_ascii_case("basic ") {
        return None;
    }
    let decoded = base64_decode(header.get(6..)?)?;
    let decoded = String::from_utf8_lossy(&decoded);
    let (user, password) = decoded.split_once(':')?;
    if user.is_empty() {
        return None;
    }
    Some((user.to_owned(), password.to_owned()))
}

#[cfg(test)]
mod tests;
