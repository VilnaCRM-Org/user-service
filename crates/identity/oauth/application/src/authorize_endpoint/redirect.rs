//! The URIs of the authorization endpoint: the redirect that carries the code or the error, built
//! as League's `makeRedirectUri` and `OAuthServerException::generateHttpResponse` build them.

use std::fmt::Write as _;

/// `urlencode` of PHP, which `http_build_query` applies: letters, digits and `-_.` stay, a space
/// is `+`, every other byte is `%XX`.
fn php_urlencode(text: &str, out: &mut String) {
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            other => {
                let _written = write!(out, "%{other:02X}");
            }
        }
    }
}

/// `http_build_query` over `params`; a parameter without a value (PHP `null`) is left out.
fn build_query(params: &[(&str, Option<&str>)]) -> String {
    let mut query = String::new();
    for (name, value) in params {
        let Some(value) = value else { continue };
        if !query.is_empty() {
            query.push('&');
        }
        php_urlencode(name, &mut query);
        query.push('=');
        php_urlencode(value, &mut query);
    }
    query
}

/// `makeRedirectUri`: `uri`, then `?` (or `&` when it has a query already) and the query of
/// `params`.
#[must_use]
pub fn make_redirect_uri(uri: &str, params: &[(&str, Option<&str>)]) -> String {
    let delimiter = if uri.contains('?') { '&' } else { '?' };
    format!("{uri}{delimiter}{}", build_query(params))
}

/// The `Location` of an error that is answered as a redirect.
///
/// It is the base URI of the error, a delimiter and the payload of the error. A base URI with a
/// fragment takes the payload with `&`, as the bundle's controller asks League to do.
#[must_use]
pub fn error_location(base: &str, payload: &[(&str, Option<&str>)]) -> String {
    let delimiter = if base.contains('#') || base.contains('?') {
        '&'
    } else {
        '?'
    };
    format!("{base}{delimiter}{}", build_query(payload))
}

#[cfg(test)]
mod tests;
