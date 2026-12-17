//! The input object `removeAvatarUserInput`, written out instead of derived.
//!
//! `async-graphql` derives the parser of an input object from tokens that carry no span of this
//! source, so a coverage run reports it as never executed however often it runs. The expansion
//! below is the same schema entry and the same parser, with the code in this file.

use std::borrow::Cow;

use async_graphql::indexmap::IndexMap;
use async_graphql::registry::{Deprecation, MetaInputValue, MetaType, MetaTypeId, Registry};
use async_graphql::{
    ID, InputObjectType, InputType, InputValueError, InputValueResult, Name, Value,
};

const NAME: &str = "removeAvatarUserInput";
const DESCRIPTION: &str = "RemoveAvatars a User.";
const ID_FIELD: &str = "id";
const CLIENT_MUTATION_ID: &str = "clientMutationId";

/// The arguments of `removeAvatarUser`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveAvatarUserInput {
    /// The IRI of the user whose avatar is removed.
    pub id: ID,
    /// Echoed in the payload.
    pub client_mutation_id: Option<String>,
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
    let id = <ID as InputType>::create_type_info(registry);
    let echoed = <Option<String> as InputType>::create_type_info(registry);
    let input_fields: IndexMap<String, MetaInputValue> =
        [field(ID_FIELD, id), field(CLIENT_MUTATION_ID, echoed)]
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
) -> Result<T, InputValueError<RemoveAvatarUserInput>> {
    T::parse(object.get(name).cloned()).map_err(InputValueError::propagate)
}

impl InputType for RemoveAvatarUserInput {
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
            id: member(&object, ID_FIELD)?,
            client_mutation_id: member(&object, CLIENT_MUTATION_ID)?,
        })
    }

    fn to_value(&self) -> Value {
        let mut map = IndexMap::new();
        map.insert(Name::new(ID_FIELD), InputType::to_value(&self.id));
        map.insert(
            Name::new(CLIENT_MUTATION_ID),
            InputType::to_value(&self.client_mutation_id),
        );
        Value::Object(map)
    }

    fn as_raw_value(&self) -> Option<&Self::RawValueType> {
        Some(self)
    }
}

impl InputObjectType for RemoveAvatarUserInput {}

#[cfg(test)]
mod tests;
