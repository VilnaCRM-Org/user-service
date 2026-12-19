//! The cursor connection types of API Platform: `{Resource}CursorConnection`,
//! `{Resource}Edge` and `{Resource}PageInfo`.

use std::borrow::Cow;
use std::marker::PhantomData;

use async_graphql::{OutputType, SimpleObject, TypeName};

use super::cursor::{Window, encode};

/// A resource that a connection lists: its GraphQL type name gives the names of the three types.
pub trait Resource: OutputType {
    /// The name of the GraphQL type, such as `User`.
    const NAME: &'static str;
}

/// Edge of a resource.
#[derive(Debug, SimpleObject)]
#[graphql(name_type)]
pub struct Edge<T: Resource> {
    /// The item.
    pub node: Option<T>,
    /// The offset cursor of the item.
    pub cursor: String,
}

impl<T: Resource> TypeName for Edge<T> {
    fn type_name() -> Cow<'static, str> {
        Cow::Owned([T::NAME, "Edge"].concat())
    }
}

/// Information about the current page.
#[derive(Debug, SimpleObject)]
#[graphql(name_type)]
pub struct PageInfo<T: Resource> {
    /// Cursor of the last item.
    pub end_cursor: Option<String>,
    /// Cursor of the first item.
    pub start_cursor: Option<String>,
    /// Whether an item follows the page.
    pub has_next_page: bool,
    /// Whether an item precedes the page.
    pub has_previous_page: bool,
    /// Ties the page information to its resource.
    #[graphql(skip)]
    pub resource: PhantomData<T>,
}

impl<T: Resource> TypeName for PageInfo<T> {
    fn type_name() -> Cow<'static, str> {
        Cow::Owned([T::NAME, "PageInfo"].concat())
    }
}

/// Cursor connection of a resource.
#[derive(Debug, SimpleObject)]
#[graphql(name_type)]
pub struct CursorConnection<T: Resource> {
    /// The edges of the page.
    pub edges: Option<Vec<Option<Edge<T>>>>,
    /// The page.
    pub page_info: PageInfo<T>,
    /// The number of items of the whole collection.
    pub total_count: i32,
}

impl<T: Resource> TypeName for CursorConnection<T> {
    fn type_name() -> Cow<'static, str> {
        Cow::Owned([T::NAME, "CursorConnection"].concat())
    }
}

impl<T: Resource> CursorConnection<T> {
    /// The connection of `items`, which are the items of `window` of a collection of `total`.
    #[must_use]
    pub fn new(items: Vec<T>, window: Window, total: u64) -> Self {
        let edges: Vec<Option<Edge<T>>> = (window.start..)
            .zip(items)
            .map(|(offset, node)| {
                Some(Edge {
                    node: Some(node),
                    cursor: encode(offset),
                })
            })
            .collect();
        let shown = u64::try_from(edges.len()).unwrap_or(0);
        let last = window.start.saturating_add(shown);
        Self {
            page_info: PageInfo {
                end_cursor: (shown > 0).then(|| encode(last.saturating_sub(1))),
                start_cursor: (shown > 0).then(|| encode(window.start)),
                has_next_page: last < total,
                has_previous_page: window.start > 0,
                resource: PhantomData,
            },
            edges: Some(edges),
            total_count: i32::try_from(total).unwrap_or(i32::MAX),
        }
    }

    /// The connection of a collection that has no item.
    #[must_use]
    pub fn empty() -> Self {
        Self::new(Vec::new(), Window { start: 0, end: 0 }, 0)
    }
}

#[cfg(test)]
mod tests;
