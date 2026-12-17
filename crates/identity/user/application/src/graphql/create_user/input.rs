//! The input object `createUserInput`, written out instead of derived.
//!
//! `async-graphql` derives the parser of an input object from tokens that carry no span of this
//! source, so a coverage run reports it as never executed however often it runs. The expansion
//! below is the same schema entry and the same parser, with the code in this file.

use std::borrow::Cow;

use async_graphql::indexmap::IndexMap;
use async_graphql::registry::{Deprecation, MetaInputValue, MetaType, MetaTypeId, Registry};
use async_graphql::{InputObjectType, InputType, InputValueError, InputValueResult, Name, Value};

const NAME: &str = "createUserInput";
const DESCRIPTION: &str = "Creates a User.";
const CLIENT_MUTATION_ID: &str = "clientMutationId";
const EMAIL: &str = "email";
const INITIALS: &str = "initials";
const PASSWORD: &str = "password";

/// The arguments of `createUser`.
#[derive(Clone, PartialEq, Eq)]
pub struct CreateUserInput {
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
    /// The address of the new account.
    pub email: String,
    /// The initials of the new account.
    pub initials: String,
    /// The password of the new account.
    pub password: String,
}

impl std::fmt::Debug for CreateUserInput {
    /// Prints the address and leaves the password out of every log line.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CreateUserInput")
            .field("email", &self.email)
            .finish_non_exhaustive()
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
        field(EMAIL, text.clone()),
        field(INITIALS, text.clone()),
        field(PASSWORD, text),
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
) -> Result<T, InputValueError<CreateUserInput>> {
    T::parse(object.get(name).cloned()).map_err(InputValueError::propagate)
}

impl InputType for CreateUserInput {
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
            initials: member(&object, INITIALS)?,
            password: member(&object, PASSWORD)?,
        })
    }

    fn to_value(&self) -> Value {
        let mut map = IndexMap::new();
        map.insert(
            Name::new(CLIENT_MUTATION_ID),
            InputType::to_value(&self.client_mutation_id),
        );
        map.insert(Name::new(EMAIL), InputType::to_value(&self.email));
        map.insert(Name::new(INITIALS), InputType::to_value(&self.initials));
        map.insert(Name::new(PASSWORD), InputType::to_value(&self.password));
        Value::Object(map)
    }

    fn as_raw_value(&self) -> Option<&Self::RawValueType> {
        Some(self)
    }
}

impl InputObjectType for CreateUserInput {}

#[cfg(test)]
mod tests;
