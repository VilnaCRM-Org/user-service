//! The mutations a GraphQL request runs: the root fields of the selected operation, with the
//! `input` argument of each resolved from literals and variables.

use std::collections::{BTreeMap, HashSet};

use async_graphql::parser::parse_query;
use async_graphql::parser::types::{
    DocumentOperations, ExecutableDocument, Field, OperationDefinition, OperationType, Selection,
    SelectionSet,
};
use async_graphql::{Name, Value};

/// How deep selection sets may nest before the document is left alone: the parser recurses on
/// them, and a document deeper than this is refused by the schema limits anyway.
const MAX_NESTING: usize = 64;

/// One root mutation field and its resolved `input`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// The name of the field (`signInUser`, ...).
    pub field: String,
    /// The value of the `input` argument; an object, a list or nothing at all.
    pub input: Value,
}

impl Invocation {
    /// The text under `key` of the input, when it is a non-empty string.
    #[must_use]
    pub fn text(&self, key: &str) -> Option<&str> {
        if let Value::Object(map) = &self.input
            && let Some(Value::String(text)) = map.get(key)
            && !text.is_empty()
        {
            Some(text)
        } else {
            None
        }
    }
}

/// The mutations of `query`, the operation `operation_name` (or the only one) with `variables`;
/// nothing when the document does not parse, selects no operation or selects a query.
#[must_use]
pub fn invocations(
    query: &str,
    operation_name: Option<&str>,
    variables: &BTreeMap<String, Value>,
) -> Vec<Invocation> {
    if nesting(query) > MAX_NESTING {
        return Vec::new();
    }
    let Ok(document) = parse_query(query) else {
        return Vec::new();
    };
    let Some(operation) = select(&document, operation_name) else {
        return Vec::new();
    };
    let variables = with_defaults(operation, variables);
    root_fields(&document, operation)
        .into_iter()
        .map(|field| Invocation {
            field: field.name.node.to_string(),
            input: input_of(field, &variables),
        })
        .collect()
}

/// The deepest nesting of `{` in the text.
fn nesting(query: &str) -> usize {
    let mut depth = 0_usize;
    let mut deepest = 0_usize;
    for character in query.chars() {
        match character {
            '{' => {
                depth = depth.saturating_add(1);
                deepest = deepest.max(depth);
            }
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

fn select<'d>(
    document: &'d ExecutableDocument,
    name: Option<&str>,
) -> Option<&'d OperationDefinition> {
    let operation = match (&document.operations, name) {
        (DocumentOperations::Single(operation), None) => &operation.node,
        (DocumentOperations::Multiple(operations), None) if operations.len() == 1 => {
            &operations.values().next()?.node
        }
        (DocumentOperations::Multiple(operations), Some(name)) => &operations.get(name)?.node,
        _ => return None,
    };
    (operation.ty == OperationType::Mutation).then_some(operation)
}

/// The variables of the request, plus the default of every variable the request leaves out.
fn with_defaults(
    operation: &OperationDefinition,
    given: &BTreeMap<String, Value>,
) -> BTreeMap<String, Value> {
    let mut variables = given.clone();
    for definition in &operation.variable_definitions {
        let name = definition.node.name.node.to_string();
        if let Some(default) = &definition.node.default_value
            && !variables.contains_key(&name)
        {
            variables.insert(name, default.node.clone());
        }
    }
    variables
}

/// The root fields, fragments followed once, the first of each response key kept.
fn root_fields<'d>(
    document: &'d ExecutableDocument,
    operation: &'d OperationDefinition,
) -> Vec<&'d Field> {
    let mut visited = HashSet::new();
    let mut fields = Vec::new();
    collect(
        document,
        &operation.selection_set.node,
        &mut visited,
        &mut fields,
    );
    let mut seen = HashSet::new();
    fields
        .into_iter()
        .filter(|field| seen.insert(response_key(field)))
        .collect()
}

fn response_key(field: &Field) -> &str {
    field
        .alias
        .as_ref()
        .map_or(field.name.node.as_str(), |alias| alias.node.as_str())
}

fn collect<'d>(
    document: &'d ExecutableDocument,
    set: &'d SelectionSet,
    visited: &mut HashSet<&'d str>,
    fields: &mut Vec<&'d Field>,
) {
    for selection in &set.items {
        match &selection.node {
            Selection::Field(field) => fields.push(&field.node),
            Selection::InlineFragment(fragment) => {
                collect(document, &fragment.node.selection_set.node, visited, fields);
            }
            Selection::FragmentSpread(spread) => {
                let name = spread.node.fragment_name.node.as_str();
                if let Some(fragment) = document.fragments.get(name)
                    && visited.insert(name)
                {
                    collect(document, &fragment.node.selection_set.node, visited, fields);
                }
            }
        }
    }
}

/// The `input` argument of the field with its variables replaced; a variable that has no value
/// is null, and what is not an object or a list is nothing.
fn input_of(field: &Field, variables: &BTreeMap<String, Value>) -> Value {
    let argument = field
        .arguments
        .iter()
        .find(|(name, _value)| name.node.as_str() == "input");
    let Some((_name, value)) = argument else {
        return Value::Null;
    };
    let resolved = value
        .node
        .clone()
        .into_const_with(|name: Name| {
            Ok::<_, std::convert::Infallible>(
                variables.get(name.as_str()).cloned().unwrap_or(Value::Null),
            )
        })
        .unwrap_or(Value::Null);
    if matches!(resolved, Value::Object(_) | Value::List(_)) {
        resolved
    } else {
        Value::Null
    }
}

#[cfg(test)]
mod tests;
