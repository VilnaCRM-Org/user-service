//! The input objects of the scaffolded mutations, written out instead of derived.
//!
//! `async-graphql` derives the parser of an input object from tokens that carry no span of this
//! source, so a coverage run reports it as never executed however often it runs. The expansion
//! below is the same schema entry and the same parser, with the code in this file.

use async_graphql::indexmap::IndexMap;
use async_graphql::registry::{Deprecation, MetaInputValue, MetaType, MetaTypeId, Registry};
use async_graphql::{ID, InputType, InputValueError, Name, Value};

const CLIENT_MUTATION_ID: &str = "clientMutationId";
const ID_FIELD: &str = "id";

fn field(name: &str, description: &str, ty: &str) -> MetaInputValue {
    MetaInputValue {
        name: name.to_owned(),
        description: Some(description.to_owned()),
        ty: ty.to_owned(),
        deprecation: Deprecation::NoDeprecated,
        default_value: None,
        visible: None,
        inaccessible: false,
        tags: Vec::new(),
        is_secret: false,
        directive_invocations: Vec::new(),
    }
}

/// The schema entry of the input object `name`, with the `id` field when `with_id`.
pub(crate) fn register<T: InputType>(
    registry: &mut Registry,
    name: &str,
    description: &str,
    with_id: bool,
) -> String {
    let rust_typename = std::any::type_name::<T>();
    registry.create_input_type::<T, _>(MetaTypeId::InputObject, |registry| {
        entry(registry, name, description, with_id, rust_typename)
    })
}

/// The meta type of an input object, which holds no generic code to leave half run.
fn entry(
    registry: &mut Registry,
    name: &str,
    description: &str,
    with_id: bool,
    rust_typename: &'static str,
) -> MetaType {
    let mut fields = IndexMap::new();
    let echoed = <Option<String> as InputType>::create_type_info(registry);
    fields.insert(
        CLIENT_MUTATION_ID.to_owned(),
        field(CLIENT_MUTATION_ID, "Echoed in the payload.", &echoed),
    );
    if with_id {
        let id = <ID as InputType>::create_type_info(registry);
        fields.insert(
            ID_FIELD.to_owned(),
            field(ID_FIELD, "The IRI of the resource.", &id),
        );
    }
    MetaType::InputObject {
        name: name.to_owned(),
        description: Some(description.to_owned()),
        input_fields: fields,
        visible: None,
        inaccessible: false,
        tags: Vec::new(),
        rust_typename: Some(rust_typename),
        oneof: false,
        directive_invocations: Vec::new(),
    }
}

/// The `id` and the `clientMutationId` of an input value; the `id` is read only when `with_id`.
///
/// # Errors
///
/// The value is not an object, or a field is not what its type says.
pub(crate) fn read(
    value: Option<Value>,
    name: &str,
    with_id: bool,
) -> Result<(ID, Option<String>), InputValueError<String>> {
    let Some(Value::Object(object)) = value else {
        let found = value.unwrap_or_default();
        return Err(InputValueError::custom(format!(
            "Expected input type \"{name}\", found {found}."
        )));
    };
    let id = if with_id {
        <ID as InputType>::parse(object.get(ID_FIELD).cloned())
            .map_err(InputValueError::propagate)?
    } else {
        ID::default()
    };
    let echoed = <Option<String> as InputType>::parse(object.get(CLIENT_MUTATION_ID).cloned())
        .map_err(InputValueError::propagate)?;
    Ok((id, echoed))
}

/// The input value of an input object.
#[must_use]
pub(crate) fn write(id: Option<&ID>, client_mutation_id: Option<&String>) -> Value {
    let mut map = IndexMap::new();
    if let Some(id) = id {
        map.insert(Name::new(ID_FIELD), <ID as InputType>::to_value(id));
    }
    map.insert(
        Name::new(CLIENT_MUTATION_ID),
        <Option<String> as InputType>::to_value(&client_mutation_id.cloned()),
    );
    Value::Object(map)
}

/// Implements the input type `$type` named `$name`, with the constructor and the writer that
/// differ between an input with an `id` and one without.
macro_rules! input_type {
    ($type:ident, $name:expr, $description:expr, with_id: $with_id:literal, |$id:ident, $echoed:ident| $build:expr, |$this:ident| $write:expr) => {
        impl async_graphql::InputType for $type {
            type RawValueType = Self;

            fn type_name() -> std::borrow::Cow<'static, str> {
                std::borrow::Cow::Borrowed($name)
            }

            fn create_type_info(registry: &mut async_graphql::registry::Registry) -> String {
                $crate::graphql::artefacts::input::register::<Self>(
                    registry,
                    $name,
                    $description,
                    $with_id,
                )
            }

            fn parse(value: Option<async_graphql::Value>) -> async_graphql::InputValueResult<Self> {
                let ($id, $echoed) =
                    $crate::graphql::artefacts::input::read(value, $name, $with_id)
                        .map_err(async_graphql::InputValueError::propagate)?;
                Ok($build)
            }

            fn to_value(&self) -> async_graphql::Value {
                let $this = self;
                $write
            }

            fn as_raw_value(&self) -> Option<&Self::RawValueType> {
                Some(self)
            }
        }

        impl async_graphql::InputObjectType for $type {}
    };
}

pub(crate) use input_type;
