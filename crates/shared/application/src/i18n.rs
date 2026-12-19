//! Language negotiation: the `Accept-Language` header chooses the language of a request, and
//! `Content-Language` tells which one was chosen.

use std::convert::Infallible;

use axum::extract::{FromRequestParts, Request};
use axum::http::HeaderValue;
use axum::http::header::{ACCEPT_LANGUAGE, CONTENT_LANGUAGE};
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use shared_domain::Locale;

/// The locale of a header value such as `uk-UA,uk;q=0.9,en;q=0.8`.
///
/// Tags are tried from the highest quality to the lowest, equal qualities in the order written;
/// a regional tag matches its language. A header that names no supported language, or is absent,
/// gives English.
#[must_use]
pub fn negotiate(header: Option<&str>) -> Locale {
    let mut ranges: Vec<(u16, Locale)> = header
        .unwrap_or_default()
        .split(',')
        .filter_map(parse_range)
        .collect();
    ranges.sort_by_key(|&(quality, _locale)| std::cmp::Reverse(quality));
    ranges
        .first()
        .map_or_else(Locale::default, |&(_quality, locale)| locale)
}

/// One `tag;q=value` element: the thousandths of its quality and its locale, or `None` when the
/// language is unsupported, the quality is invalid or the quality is zero.
fn parse_range(element: &str) -> Option<(u16, Locale)> {
    let mut parts = element.split(';');
    let locale = Locale::from_tag(parts.next()?)?;
    let quality = parts.next().map_or(Some(1000), parse_quality)?;
    (quality > 0).then_some((quality, locale))
}

/// The thousandths of `q=0.85`; `None` for anything but a number from 0 to 1.
fn parse_quality(parameter: &str) -> Option<u16> {
    let value = parameter.trim().strip_prefix("q=")?;
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let digits = format!("{fraction:0<3}");
    let thousandths: u16 = digits.get(..3)?.parse().ok()?;
    match whole {
        "1" if thousandths == 0 => Some(1000),
        "0" => Some(thousandths),
        _ => None,
    }
}

/// Chooses the language of the request, keeps it in the request extensions as a [`Locale`] and
/// sets `Content-Language` on the response.
pub async fn negotiate_locale(mut request: Request, next: Next) -> Response {
    let locale = negotiate(
        request
            .headers()
            .get(ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    );
    request.extensions_mut().insert(locale);
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(CONTENT_LANGUAGE, HeaderValue::from_static(locale.code()));
    response
}

/// The locale `negotiate_locale` chose for the request; English when the middleware did not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestLocale(pub Locale);

impl<S: Send + Sync> FromRequestParts<S> for RequestLocale {
    type Rejection = Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(Ok(Self(
            parts
                .extensions
                .get::<Locale>()
                .copied()
                .unwrap_or_default(),
        )))
    }
}

#[cfg(test)]
mod tests;
