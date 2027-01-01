//! The language of a GraphQL request, for the resolvers whose command writes a mail.

use async_graphql::Context;
use shared_domain::Locale;

/// The locale that the transport put into the request data, which is the one `Accept-Language`
/// chose; English when there is none.
#[must_use]
pub fn request_locale(ctx: &Context<'_>) -> Locale {
    ctx.data_opt::<Locale>().copied().unwrap_or_default()
}

#[cfg(test)]
mod tests;
