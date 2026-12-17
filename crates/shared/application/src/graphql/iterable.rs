//! The `Iterable` scalar of API Platform.

use async_graphql::{ScalarType, Value};

/// Value of the `Iterable` scalar: any list or object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Iterable(pub Value);

/// The `Iterable` scalar type represents an array or a Traversable with any kind of data.
#[async_graphql::Scalar(name = "Iterable")]
impl ScalarType for Iterable {
    fn parse(value: Value) -> async_graphql::InputValueResult<Self> {
        Ok(Self(value))
    }

    fn to_value(&self) -> Value {
        self.0.clone()
    }
}

#[cfg(test)]
mod tests;
