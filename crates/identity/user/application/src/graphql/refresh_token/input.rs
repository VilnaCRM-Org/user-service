//! The input object `refreshTokenUserInput`, written out instead of derived.
//!
//! `async-graphql` derives the parser of an input object from tokens that carry no span of this
//! source, so a coverage run reports it as never executed however often it runs. The expansion
//! below is the same schema entry and the same parser, with the code in this file.

use std::borrow::Cow;

use async_graphql::indexmap::IndexMap;
use async_graphql::registry::{Deprecation, MetaInputValue, MetaType, MetaTypeId, Registry};
use async_graphql::{InputObjectType, InputType, InputValueError, InputValueResult, Name, Value};

use crate::command::refresh_token::RefreshTokenRequest;
use crate::http::refresh_token::body::RefreshTokenBody;

const NAME: &str = "refreshTokenUserInput";
const DESCRIPTION: &str = "RefreshTokens a AuthPayload.";
const CLIENT_MUTATION_ID: &str = "clientMutationId";
const REFRESH_TOKEN: &str = "refreshToken";

/// The arguments of `signInUser`.
#[derive(Clone, PartialEq, Eq)]
pub struct RefreshTokenUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
    /// The refresh token the client holds.
    pub refresh_token: String,
}

impl std::fmt::Debug for RefreshTokenUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshTokenUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

impl RefreshTokenUserInput {
    /// The body that the rules of the refresh check, and the request that it makes.
    #[must_use]
    pub fn into_parts(self) -> (RefreshTokenBody, RefreshTokenRequest) {
        let request = RefreshTokenRequest {
            refresh_token: self.refresh_token.clone(),
        };
        (
            RefreshTokenBody {
                refresh_token: self.refresh_token,
            },
            request,
        )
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
        field(REFRESH_TOKEN, text),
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
) -> Result<T, InputValueError<RefreshTokenUserInput>> {
    T::parse(object.get(name).cloned()).map_err(InputValueError::propagate)
}

impl InputType for RefreshTokenUserInput {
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
            refresh_token: member(&object, REFRESH_TOKEN)?,
        })
    }

    fn to_value(&self) -> Value {
        let mut map = IndexMap::new();
        map.insert(
            Name::new(CLIENT_MUTATION_ID),
            InputType::to_value(&self.client_mutation_id),
        );
        map.insert(
            Name::new(REFRESH_TOKEN),
            InputType::to_value(&self.refresh_token),
        );
        Value::Object(map)
    }

    fn as_raw_value(&self) -> Option<&Self::RawValueType> {
        Some(self)
    }
}

impl InputObjectType for RefreshTokenUserInput {}

#[cfg(test)]
mod tests;
