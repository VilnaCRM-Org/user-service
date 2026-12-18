//! The input objects of the mutations, implemented here instead of derived.
//!
//! `async-graphql` derives the parser of an input object from tokens that carry no span of this
//! source, so a coverage run reports it as never executed however often it runs. The expansion of
//! [`input_object`] is the same schema entry and the same parser, with the code in this file.

/// Implements the input object `$name` for the struct `$type`: the schema entry with the
/// description `$description` and the fields `$field` of the GraphQL names `$gql`, the parser, the
/// writer and the raw value.
macro_rules! input_object {
    ($type:ident, $name:literal, $description:literal, { $($field:ident : $ty:ty => $gql:literal),+ $(,)? }) => {
        impl ::async_graphql::InputType for $type {
            type RawValueType = Self;

            fn type_name() -> ::std::borrow::Cow<'static, str> {
                ::std::borrow::Cow::Borrowed($name)
            }

            fn create_type_info(registry: &mut ::async_graphql::registry::Registry) -> String {
                let rust_typename = ::std::any::type_name::<Self>();
                registry.create_input_type::<Self, _>(
                    ::async_graphql::registry::MetaTypeId::InputObject,
                    |registry| {
                        let mut input_fields = ::async_graphql::indexmap::IndexMap::new();
                        $(
                            let ty = <$ty as ::async_graphql::InputType>::create_type_info(registry);
                            input_fields.insert(
                                $gql.to_owned(),
                                ::async_graphql::registry::MetaInputValue {
                                    name: $gql.to_owned(),
                                    description: None,
                                    ty,
                                    deprecation: ::async_graphql::registry::Deprecation::NoDeprecated,
                                    default_value: None,
                                    visible: None,
                                    inaccessible: false,
                                    tags: Vec::new(),
                                    is_secret: false,
                                    directive_invocations: Vec::new(),
                                },
                            );
                        )+
                        ::async_graphql::registry::MetaType::InputObject {
                            name: $name.to_owned(),
                            description: Some($description.to_owned()),
                            input_fields,
                            visible: None,
                            inaccessible: false,
                            tags: Vec::new(),
                            rust_typename: Some(rust_typename),
                            oneof: false,
                            directive_invocations: Vec::new(),
                        }
                    },
                )
            }

            fn parse(value: Option<::async_graphql::Value>) -> ::async_graphql::InputValueResult<Self> {
                let Some(::async_graphql::Value::Object(object)) = value else {
                    return Err(::async_graphql::InputValueError::expected_type(
                        value.unwrap_or_default(),
                    ));
                };
                Ok(Self {
                    $(
                        $field: <$ty as ::async_graphql::InputType>::parse(object.get($gql).cloned())
                            .map_err(::async_graphql::InputValueError::propagate)?,
                    )+
                })
            }

            fn to_value(&self) -> ::async_graphql::Value {
                let mut map = ::async_graphql::indexmap::IndexMap::new();
                $(
                    map.insert(
                        ::async_graphql::Name::new($gql),
                        <$ty as ::async_graphql::InputType>::to_value(&self.$field),
                    );
                )+
                ::async_graphql::Value::Object(map)
            }

            fn as_raw_value(&self) -> Option<&Self::RawValueType> {
                Some(self)
            }
        }

        impl ::async_graphql::InputObjectType for $type {}
    };
}

pub(crate) use input_object;

#[cfg(test)]
mod tests;
