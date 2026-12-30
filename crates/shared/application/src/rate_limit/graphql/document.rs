//! The mutations a GraphQL request runs: the root fields of the selected operation, with the
//! `input` argument of each resolved from literals and variables.

use std::collections::{BTreeMap, HashSet};

use async_graphql::parser::parse_query;
use async_graphql::parser::types::{
    DocumentOperations, ExecutableDocument, Field, OperationDefinition, OperationType, Selection,
    SelectionSet,
};
use async_graphql::{Name, Value};

use crate::graphql::is_too_large;

/// How deep braces and brackets may nest before the document is not handed to the parser: it
/// recurses on them, and how deep it can go must not decide what is counted. The count ignores comments and string literals, so the guard cannot be reached
/// with text that is not part of the document.
const MAX_NESTING: usize = 64;

/// The bytes that a name (or a number) of the document may have. The library repeats the names in
/// every error that it reports.
const MAX_NAME: usize = 128;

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
///
/// A document over the guards (nesting, long names) is not parsed; it fails closed: the throttled mutations
/// whose names appear in it are counted, with no input. A document that the schema rejects (it
/// does not parse, or its selections are deeper than the schema limit) may be counted too, which
/// only costs the caller a token, while a document that the schema runs is never skipped.
#[must_use]
pub fn invocations(
    query: &str,
    operation_name: Option<&str>,
    variables: &BTreeMap<String, Value>,
) -> Vec<Invocation> {
    if is_unreadable(query) {
        return named(query);
    }
    let Ok(document) = parse_query(query) else {
        return Vec::new();
    };
    let Some(operation) = select(&document, operation_name) else {
        return Vec::new();
    };
    // The schema refuses such a document; writing out its inputs could take any amount of memory.
    let named_only = is_too_large(
        &document,
        variables.iter().map(|(name, value)| (name.as_str(), value)),
    );
    let variables = with_defaults(operation, variables);
    root_fields(&document, operation)
        .into_iter()
        .map(|field| Invocation {
            field: field.name.node.to_string(),
            input: if named_only {
                Value::Null
            } else {
                input_of(field, &variables)
            },
        })
        .collect()
}

/// Whether the document is nested deeper, or has a longer name, than [`invocations`] reads, or has a
/// block string without an end, for which the parser searches again and again; the schema refuses it
/// then.
pub(crate) fn is_unreadable(query: &str) -> bool {
    let (text, blocks_close) = skeleton(query);
    !blocks_close || nesting(query) > MAX_NESTING || words(&text).any(|word| word.len() > MAX_NAME)
}

/// The deepest nesting of `{` and `[` in the text, leaving comments and string literals out.
fn nesting(query: &str) -> usize {
    let mut depth = 0_usize;
    let mut deepest = 0_usize;
    for character in skeleton(query).0.chars() {
        match character {
            '{' | '[' => {
                depth = depth.saturating_add(1);
                deepest = deepest.max(depth);
            }
            '}' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    deepest
}

/// The throttled mutations whose names stand in the document outside comments and strings, one
/// for every occurrence (each alias of a field is its own call), in order, with a null input.
fn named(query: &str) -> Vec<Invocation> {
    words(&skeleton(query).0)
        .filter(|word| super::THROTTLED_MUTATIONS.contains(word))
        .map(|word| Invocation {
            field: word.to_owned(),
            input: Value::Null,
        })
        .collect()
}

/// The names, keywords and numbers of a text without comments and strings.
fn words(skeleton: &str) -> impl Iterator<Item = &str> {
    skeleton.split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
}

/// The text with every comment, string and block string replaced by one space, so that what is
/// left is the structure of the document; and whether every block string has an end.
fn skeleton(query: &str) -> (String, bool) {
    let mut kept = String::with_capacity(query.len());
    let mut rest = query;
    // Without closing quotes three quotes are an empty string and the start of another one, as they
    // are for the parser. No later block string has them then, so none is looked for.
    let mut blocks_close = true;
    while let Some(character) = rest.chars().next() {
        let block = blocks_close
            .then(|| {
                rest.strip_prefix("\"\"\"")
                    .map(|_content| block_string(rest))
            })
            .flatten();
        blocks_close &= block != Some(None);
        let skipped = match character {
            '"' => block.flatten().unwrap_or_else(|| string(rest)),
            '#' => rest.find(['\n', '\r']).unwrap_or(rest.len()),
            _ => {
                kept.push(character);
                character.len_utf8()
            }
        };
        if matches!(character, '"' | '#') {
            kept.push(' ');
        }
        // At least one byte, so the walk ends whatever a length function answers.
        rest = rest.get(skipped.max(1)..).unwrap_or_default();
    }
    (kept, blocks_close)
}

/// The length of the block string at the head of `text`, up to its closing quotes (`\"""` escapes
/// them), or `None` when it has none.
fn block_string(text: &str) -> Option<usize> {
    let mut index = 3_usize;
    while let Some(tail) = text.get(index..).filter(|tail| !tail.is_empty()) {
        if tail.starts_with("\\\"\"\"") {
            index = index.saturating_add(4);
        } else if tail.starts_with("\"\"\"") {
            return Some(index.saturating_add(3));
        } else {
            index = index.saturating_add(tail.chars().next().map_or(1, char::len_utf8));
        }
    }
    None
}

/// The length of the string at the head of `text`, up to its closing quote, its line end (a
/// string cannot span lines) or the end of the text.
fn string(text: &str) -> usize {
    let mut index = 1_usize;
    while let Some(character) = text.get(index..).and_then(|tail| tail.chars().next()) {
        match character {
            '"' => return index.saturating_add(1),
            '\n' | '\r' => return index,
            '\\' => {
                index = index.saturating_add(1);
                let escaped = text
                    .get(index..)
                    .and_then(|tail| tail.chars().next())
                    .filter(|escaped| !matches!(escaped, '\n' | '\r'));
                index = index.saturating_add(escaped.map_or(0, char::len_utf8));
            }
            _ => index = index.saturating_add(character.len_utf8()),
        }
    }
    text.len()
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

/// The root mutations, fragments followed once, the first of each response key kept: the schema
/// refuses a document in which a mutation shares its key. `__typename` is no mutation and never hides one.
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
        .filter(|field| field.name.node.as_str() != "__typename")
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
