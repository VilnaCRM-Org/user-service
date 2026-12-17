//! The input objects of the four two-factor mutations, written out instead of derived.
//!
//! `async-graphql` derives the parser of an input object from tokens that carry no span of this
//! source, so a coverage run reports it as never executed however often it runs. The expansion
//! below is the same schema entry and the same parser, with the code in this file (see
//! `graphql/sign_in/input.rs`).

use std::borrow::Cow;

use async_graphql::indexmap::IndexMap;
use async_graphql::registry::{Deprecation, MetaInputValue, MetaType, MetaTypeId, Registry};
use async_graphql::{InputObjectType, InputType, InputValueError, InputValueResult, Name, Value};

const CLIENT_MUTATION_ID: &str = "clientMutationId";
const TWO_FACTOR_CODE: &str = "twoFactorCode";

fn field(name: &str, ty: String) -> (Name, MetaInputValue) {
    (
        Name::new(name),
        MetaInputValue {
            name: name.to_owned(),
            description: None,
            ty,
            deprecation: Deprecation::NoDeprecated,
            default_value: None,
            visible: None,
            inaccessible: false,
            tags: Vec::new(),
            is_secret: false,
            directive_invocations: Vec::new(),
        },
    )
}

fn entry(
    registry: &mut Registry,
    rust_typename: &'static str,
    name: &str,
    description: &str,
    with_code: bool,
) -> MetaType {
    let echoed = <Option<String> as InputType>::create_type_info(registry);
    let mut fields = vec![field(CLIENT_MUTATION_ID, echoed)];
    if with_code {
        let text = <String as InputType>::create_type_info(registry);
        fields.push(field(TWO_FACTOR_CODE, text));
    }
    let input_fields: IndexMap<String, MetaInputValue> = fields
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect();
    MetaType::InputObject {
        name: name.to_owned(),
        description: Some(description.to_owned()),
        input_fields,
        visible: None,
        inaccessible: false,
        tags: Vec::new(),
        rust_typename: Some(rust_typename),
        oneof: false,
        directive_invocations: Vec::new(),
    }
}

fn member<T: InputType, O: InputType>(
    object: &IndexMap<Name, Value>,
    name: &str,
) -> Result<T, InputValueError<O>> {
    T::parse(object.get(name).cloned()).map_err(InputValueError::propagate)
}

fn object<O: InputType>(value: Option<Value>) -> Result<IndexMap<Name, Value>, InputValueError<O>> {
    match value {
        Some(Value::Object(object)) => Ok(object),
        other => Err(InputValueError::expected_type(other.unwrap_or_default())),
    }
}

/// One input object; `with_code` says whether it has the `twoFactorCode`.
macro_rules! input {
    ($input:ident, $name:literal, $description:literal, with_code: false) => {
        #[doc = $description]
        #[expect(
            clippy::doc_markdown,
            reason = "the description is the one of the contract snapshot, verbatim"
        )]
        #[derive(Clone, PartialEq, Eq)]
        pub struct $input {
            /// Echoed in the payload.
            pub client_mutation_id: Option<String>,
        }

        input!(@common $input, $name, $description, false, |object| {
            Ok(Self { client_mutation_id: member(&object, CLIENT_MUTATION_ID)? })
        }, |this, map| {
            map.insert(Name::new(CLIENT_MUTATION_ID), InputType::to_value(&this.client_mutation_id));
        });
    };
    ($input:ident, $name:literal, $description:literal, with_code: true) => {
        #[doc = $description]
        #[expect(
            clippy::doc_markdown,
            reason = "the description is the one of the contract snapshot, verbatim"
        )]
        #[derive(Clone, PartialEq, Eq)]
        pub struct $input {
            /// Echoed in the payload.
            pub client_mutation_id: Option<String>,
            /// The code of the authenticator application or a recovery code.
            pub two_factor_code: String,
        }

        input!(@common $input, $name, $description, true, |object| {
            Ok(Self {
                client_mutation_id: member(&object, CLIENT_MUTATION_ID)?,
                two_factor_code: member(&object, TWO_FACTOR_CODE)?,
            })
        }, |this, map| {
            map.insert(Name::new(CLIENT_MUTATION_ID), InputType::to_value(&this.client_mutation_id));
            map.insert(Name::new(TWO_FACTOR_CODE), InputType::to_value(&this.two_factor_code));
        });
    };
    (@common $input:ident, $name:literal, $description:literal, $with_code:literal, $parse:expr, $write:expr) => {
        impl std::fmt::Debug for $input {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($input))
                    .field("client_mutation_id", &self.client_mutation_id)
                    .finish_non_exhaustive()
            }
        }

        impl InputType for $input {
            type RawValueType = Self;

            fn type_name() -> Cow<'static, str> {
                Cow::Borrowed($name)
            }

            fn create_type_info(registry: &mut Registry) -> String {
                let rust_typename = std::any::type_name::<Self>();
                registry.create_input_type::<Self, _>(MetaTypeId::InputObject, |registry| {
                    entry(registry, rust_typename, $name, $description, $with_code)
                })
            }

            fn parse(value: Option<Value>) -> InputValueResult<Self> {
                let object = object::<Self>(value)?;
                let parse: fn(IndexMap<Name, Value>) -> InputValueResult<Self> = $parse;
                parse(object)
            }

            fn to_value(&self) -> Value {
                let mut map = IndexMap::new();
                let write: fn(&Self, &mut IndexMap<Name, Value>) = $write;
                write(self, &mut map);
                Value::Object(map)
            }

            fn as_raw_value(&self) -> Option<&Self::RawValueType> {
                Some(self)
            }
        }

        impl InputObjectType for $input {}
    };
}

input!(
    SetupTwoFactorUserInput,
    "setupTwoFactorUserInput",
    "SetupTwoFactors a AuthPayload.",
    with_code: false
);
input!(
    ConfirmTwoFactorUserInput,
    "confirmTwoFactorUserInput",
    "ConfirmTwoFactors a AuthPayload.",
    with_code: true
);
input!(
    DisableTwoFactorUserInput,
    "disableTwoFactorUserInput",
    "DisableTwoFactors a AuthPayload.",
    with_code: true
);
input!(
    RegenerateRecoveryCodesUserInput,
    "regenerateRecoveryCodesUserInput",
    "RegenerateRecoveryCodess a AuthPayload.",
    with_code: false
);

#[cfg(test)]
mod tests;
