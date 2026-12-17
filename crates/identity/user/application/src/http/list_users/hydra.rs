//! The Hydra collection of JSON-LD and the page of a plain JSON array.

use axum::http::Uri;
use serde::Serialize;

use crate::http::get_user::document::{LdUser, USER_CONTEXT, USER_IRI, UserOutput};

/// One page of a collection that the provider holds in memory (`ArrayPaginator`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    number: u64,
    size: u64,
}

/// The `view` of a Hydra collection: the links between its pages.
#[derive(Debug, Serialize)]
pub struct View {
    #[serde(rename = "@id")]
    iri: String,
    #[serde(rename = "@type")]
    kind: &'static str,
    first: String,
    last: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    previous: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<String>,
}

/// A Hydra collection of users.
#[derive(Debug, Serialize)]
pub struct Collection<'a> {
    #[serde(rename = "@context")]
    context: &'static str,
    #[serde(rename = "@id")]
    iri: &'static str,
    #[serde(rename = "@type")]
    kind: &'static str,
    #[serde(rename = "totalItems")]
    total_items: usize,
    member: Vec<LdUser<'a>>,
    view: View,
}

impl Page {
    /// The page `number` of `size` items; both are at least 1.
    #[must_use]
    pub fn new(number: u32, size: u32) -> Self {
        Self {
            number: u64::from(number),
            size: u64::from(size),
        }
    }

    fn offset(self) -> usize {
        let skipped = self.number.saturating_sub(1).saturating_mul(self.size);
        usize::try_from(skipped).unwrap_or(usize::MAX)
    }

    fn limit(self) -> usize {
        usize::try_from(self.size).unwrap_or(usize::MAX)
    }

    /// The members of this page of `items`.
    #[must_use]
    pub fn cut(self, items: &[UserOutput]) -> Vec<&UserOutput> {
        items
            .iter()
            .skip(self.offset())
            .take(self.limit())
            .collect()
    }

    /// The Hydra collection of this page of `items`; `uri` is the request, whose query is kept in
    /// the links.
    #[must_use]
    pub fn collection<'a>(self, uri: &Uri, items: &'a [UserOutput]) -> Collection<'a> {
        let total = u64::try_from(items.len()).unwrap_or(u64::MAX);
        let last = total.div_ceil(self.size).max(1);
        let link = |page: u64| link(uri, page);
        Collection {
            context: USER_CONTEXT,
            iri: USER_IRI,
            kind: "Collection",
            total_items: items.len(),
            member: self.cut(items).into_iter().map(LdUser::member).collect(),
            view: View {
                iri: link(self.number),
                kind: "PartialCollectionView",
                first: link(1),
                last: link(last),
                previous: (self.number > 1).then(|| link(self.number.saturating_sub(1))),
                next: (self.number < last).then(|| link(self.number.saturating_add(1))),
            },
        }
    }
}

/// The path of `uri` with its query, whose `page` is `page`; the other parameters keep their
/// place, and `page` is appended when the request had none.
fn link(uri: &Uri, page: u64) -> String {
    let mut found = false;
    let mut pairs: Vec<String> = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            if pair.split('=').next() == Some("page") {
                found = true;
                format!("page={page}")
            } else {
                pair.to_owned()
            }
        })
        .collect();
    if !found {
        pairs.push(format!("page={page}"));
    }
    format!("{}?{}", uri.path(), pairs.join("&"))
}

#[cfg(test)]
mod tests;
