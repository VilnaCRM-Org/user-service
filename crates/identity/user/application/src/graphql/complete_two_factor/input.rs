//! The input object `completeTwoFactorUserInput`, written out instead of derived.
//!
//! `async-graphql` derives the parser of an input object from tokens that carry no span of this
//! source, so a coverage run reports it as never executed however often it runs. The expansion
//! below is the same schema entry and the same parser, with the code in this file.

use std::borrow::Cow;

use async_graphql::indexmap::IndexMap;
use async_graphql::registry::{Deprecation, MetaInputValue, MetaType, MetaTypeId, Registry};
use async_graphql::{InputObjectType, InputType, InputValueError, InputValueResult, Name, Value};

use crate::http::complete_two_factor::body::CompleteTwoFactorBody;

const NAME: &str = "completeTwoFactorUserInput";
const DESCRIPTION: &str = "CompleteTwoFactors a AuthPayload.";
const CLIENT_MUTATION_ID: &str = "clientMutationId";
const PENDING_SESSION_ID: &str = "pendingSessionId";
const TWO_FACTOR_CODE: &str = "twoFactorCode";

/// The arguments of `completeTwoFactorUser`.
#[derive(Clone, PartialEq, Eq)]
pub struct CompleteTwoFactorUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
    /// The identifier that the sign-in answered with.
    pub pending_session_id: String,
    /// Six digits from the authenticator, or a recovery code.
    pub two_factor_code: String,
}

impl std::fmt::Debug for CompleteTwoFactorUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompleteTwoFactorUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

impl CompleteTwoFactorUserInput {
    /// The body that the rules of the completion check.
    #[must_use]
    pub fn into_body(self) -> CompleteTwoFactorBody {
        CompleteTwoFactorBody {
            pending_session_id: self.pending_session_id,
            two_factor_code: self.two_factor_code,
        }
    }
}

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

fn entry(registry: &mut Registry, rust_typename: &'static str) -> MetaType {
    let echoed = <Option<String> as InputType>::create_type_info(registry);
    let text = <String as InputType>::create_type_info(registry);
    let input_fields: IndexMap<String, MetaInputValue> = [
        field(CLIENT_MUTATION_ID, echoed),
        field(PENDING_SESSION_ID, text.clone()),
        field(TWO_FACTOR_CODE, text),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value))
    .collect();
    MetaType::InputObject {
        name: NAME.to_owned(),
        description: Some(DESCRIPTION.to_owned()),
        input_fields,
        visible: None,
        inaccessible: false,
        tags: Vec::new(),
        rust_typename: Some(rust_typename),
        oneof: false,
        directive_invocations: Vec::new(),
    }
}

fn member<T: InputType>(
    object: &IndexMap<Name, Value>,
    name: &str,
) -> Result<T, InputValueError<CompleteTwoFactorUserInput>> {
    T::parse(object.get(name).cloned()).map_err(InputValueError::propagate)
}

impl InputType for CompleteTwoFactorUserInput {
    type RawValueType = Self;

    fn type_name() -> Cow<'static, str> {
        Cow::Borrowed(NAME)
    }

    fn create_type_info(registry: &mut Registry) -> String {
        let rust_typename = std::any::type_name::<Self>();
        registry.create_input_type::<Self, _>(MetaTypeId::InputObject, |registry| {
            entry(registry, rust_typename)
        })
    }

    fn parse(value: Option<Value>) -> InputValueResult<Self> {
        let Some(Value::Object(object)) = value else {
            return Err(InputValueError::expected_type(value.unwrap_or_default()));
        };
        Ok(Self {
            client_mutation_id: member(&object, CLIENT_MUTATION_ID)?,
            pending_session_id: member(&object, PENDING_SESSION_ID)?,
            two_factor_code: member(&object, TWO_FACTOR_CODE)?,
        })
    }

    fn to_value(&self) -> Value {
        let mut map = IndexMap::new();
        map.insert(
            Name::new(CLIENT_MUTATION_ID),
            InputType::to_value(&self.client_mutation_id),
        );
        map.insert(
            Name::new(PENDING_SESSION_ID),
            InputType::to_value(&self.pending_session_id),
        );
        map.insert(
            Name::new(TWO_FACTOR_CODE),
            InputType::to_value(&self.two_factor_code),
        );
        Value::Object(map)
    }

    fn as_raw_value(&self) -> Option<&Self::RawValueType> {
        Some(self)
    }
}

impl InputObjectType for CompleteTwoFactorUserInput {}

#[cfg(test)]
mod tests;
