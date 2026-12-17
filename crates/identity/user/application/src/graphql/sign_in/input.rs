//! The input object `signInUserInput`, written out instead of derived.
//!
//! `async-graphql` derives the parser of an input object from tokens that carry no span of this
//! source, so a coverage run reports it as never executed however often it runs. The expansion
//! below is the same schema entry and the same parser, with the code in this file.

use std::borrow::Cow;

use async_graphql::indexmap::IndexMap;
use async_graphql::registry::{Deprecation, MetaInputValue, MetaType, MetaTypeId, Registry};
use async_graphql::{InputObjectType, InputType, InputValueError, InputValueResult, Name, Value};

use crate::http::sign_in::body::SignInBody;

const NAME: &str = "signInUserInput";
const DESCRIPTION: &str = "SignIns a AuthPayload.";
const CLIENT_MUTATION_ID: &str = "clientMutationId";
const EMAIL: &str = "email";
const PASSWORD: &str = "password";
const REMEMBER_ME: &str = "rememberMe";

/// The arguments of `signInUser`.
#[derive(Clone, PartialEq, Eq)]
pub struct SignInUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
    /// The e-mail address of the account.
    pub email: String,
    /// The password of the account.
    pub password: String,
    /// Whether to stay signed in for longer.
    pub remember_me: Option<bool>,
}

impl std::fmt::Debug for SignInUserInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignInUserInput")
            .field("client_mutation_id", &self.client_mutation_id)
            .finish_non_exhaustive()
    }
}

impl SignInUserInput {
    /// The body that the rules of the sign-in check.
    #[must_use]
    pub fn into_body(self) -> SignInBody {
        SignInBody {
            email: self.email,
            password: self.password,
            remember_me: self.remember_me.unwrap_or(false),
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
    let flag = <Option<bool> as InputType>::create_type_info(registry);
    let input_fields: IndexMap<String, MetaInputValue> = [
        field(CLIENT_MUTATION_ID, echoed),
        field(EMAIL, text.clone()),
        field(PASSWORD, text),
        field(REMEMBER_ME, flag),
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
) -> Result<T, InputValueError<SignInUserInput>> {
    T::parse(object.get(name).cloned()).map_err(InputValueError::propagate)
}

impl InputType for SignInUserInput {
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
            email: member(&object, EMAIL)?,
            password: member(&object, PASSWORD)?,
            remember_me: member(&object, REMEMBER_ME)?,
        })
    }

    fn to_value(&self) -> Value {
        let mut map = IndexMap::new();
        map.insert(
            Name::new(CLIENT_MUTATION_ID),
            InputType::to_value(&self.client_mutation_id),
        );
        map.insert(Name::new(EMAIL), InputType::to_value(&self.email));
        map.insert(Name::new(PASSWORD), InputType::to_value(&self.password));
        map.insert(
            Name::new(REMEMBER_ME),
            InputType::to_value(&self.remember_me),
        );
        Value::Object(map)
    }

    fn as_raw_value(&self) -> Option<&Self::RawValueType> {
        Some(self)
    }
}

impl InputObjectType for SignInUserInput {}

#[cfg(test)]
mod tests;
