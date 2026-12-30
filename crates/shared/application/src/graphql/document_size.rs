//! How much work a document asks of the GraphQL library.
//!
//! The library follows every spread of a fragment and copies the value of a variable into every
//! place that names it before its own limits apply. A small document could therefore ask for any
//! amount of work; the size counts it as the library would do it, and stops at the bound. The rate
//! limiters ask the same question before they write out the inputs of the mutations.

use std::collections::BTreeMap;
use std::convert::Infallible;

use async_graphql::parser::types::{
    Directive, ExecutableDocument, Field, OperationDefinition, Selection, SelectionSet,
};
use async_graphql::{Name, Positioned, Value};

/// How many parts a document may hold: operations, fragments, selections, directives, arguments,
/// and definitions and uses of variables. A spread counts the parts of its fragment again. The
/// validation may report an error for each part, and the complexity limit allows 500 fields. It
/// compares the fields of a fragment again for each fragment around it, so they count as often.
const MAX_PARTS: usize = 5_000;

/// How many arguments a field or a directive may have: the validation compares those of a field
/// with every other field of its response name. The largest field of the schema has four.
const MAX_ARGUMENTS: usize = 8;

/// How many values the arguments of these parts may hold, each variable counted with its
/// value. A body of the default size cannot reach it without repeating a variable or a fragment.
const MAX_VALUES: usize = 100_000;

/// The bytes of a text that count as one value.
const TEXT_UNIT: usize = 64;

/// Whether `document`, run with `variables`, is over one of the bounds.
pub(crate) fn is_too_large<'v>(
    document: &'v ExecutableDocument,
    variables: impl Iterator<Item = (&'v str, &'v Value)>,
) -> bool {
    let mut size = Size::of_variables(document, variables);
    let mut sets: Vec<(usize, &SelectionSet)> = Vec::new();
    for (_name, operation) in document.operations.iter() {
        size.add_parts(1);
        size.add_parts(operation.node.variable_definitions.len());
        size.add_arguments(None, &operation.node.directives);
        sets.push((0, &operation.node.selection_set.node));
    }
    let fragments: Vec<_> = document.fragments.values().collect();
    for fragment in fragments {
        size.add_parts(1);
        size.add_arguments(None, &fragment.node.directives);
        sets.push((0, &fragment.node.selection_set.node));
    }
    while let Some((around, set)) = sets.pop() {
        for item in &set.items {
            size.add_parts(around);
            size.add_selection(&item.node);
            if size.is_over() {
                return true;
            }
            sets.extend(inner_set(document, &item.node, around));
        }
    }
    size.is_over()
}

/// The selections below `selection`, those of the fragment when it is a spread, with the number of
/// fragments between them and the nearest field; there are `around` of them around `selection`.
fn inner_set<'d>(
    document: &'d ExecutableDocument,
    selection: &'d Selection,
    around: usize,
) -> Option<(usize, &'d SelectionSet)> {
    if let Selection::Field(field) = selection {
        return Some((0, &field.node.selection_set.node));
    }
    fragment_set(document, selection).map(|set| (around.saturating_add(1), set))
}

/// The selections that a fragment puts in the place of `selection`; a field has none.
pub(super) fn fragment_set<'d>(
    document: &'d ExecutableDocument,
    selection: &'d Selection,
) -> Option<&'d SelectionSet> {
    match selection {
        Selection::Field(_) => None,
        Selection::InlineFragment(fragment) => Some(&fragment.node.selection_set.node),
        Selection::FragmentSpread(spread) => document
            .fragments
            .get(&spread.node.fragment_name.node)
            .map(|fragment| &fragment.node.selection_set.node),
    }
}

/// What a walk counted so far.
#[derive(Debug, Default)]
struct Size<'d> {
    parts: usize,
    too_many_arguments: bool,
    values: usize,
    variables: BTreeMap<&'d str, usize>,
}

impl<'d> Size<'d> {
    /// Nothing counted yet; a variable weighs what its value or its largest default does.
    fn of_variables(
        document: &'d ExecutableDocument,
        given: impl Iterator<Item = (&'d str, &'d Value)>,
    ) -> Self {
        let mut variables: BTreeMap<&str, usize> =
            given.map(|(name, value)| (name, weight(value))).collect();
        for (name, default) in document
            .operations
            .iter()
            .flat_map(|(_name, operation)| defaults(&operation.node))
        {
            let known = variables.entry(name.as_str()).or_default();
            *known = weight(default).max(*known);
        }
        Self {
            variables,
            ..Self::default()
        }
    }

    const fn is_over(&self) -> bool {
        self.too_many_arguments || self.parts > MAX_PARTS || self.values > MAX_VALUES
    }

    const fn add_parts(&mut self, parts: usize) {
        self.parts = self.parts.saturating_add(parts);
    }

    fn add_selection(&mut self, selection: &Selection) {
        self.add_parts(1);
        match selection {
            Selection::Field(field) => {
                self.add_arguments(Some(&field.node), &field.node.directives);
            }
            Selection::InlineFragment(fragment) => {
                self.add_arguments(None, &fragment.node.directives);
            }
            Selection::FragmentSpread(spread) => {
                self.add_arguments(None, &spread.node.directives);
            }
        }
    }

    /// Adds what the arguments of `field` and of `directives` hold, their variables written out.
    fn add_arguments(&mut self, field: Option<&Field>, directives: &[Positioned<Directive>]) {
        self.add_parts(directives.len());
        let own = field.map(|field| &field.arguments);
        let others = directives.iter().map(|directive| &directive.node.arguments);
        for arguments in own.into_iter().chain(others) {
            self.too_many_arguments |= arguments.len() > MAX_ARGUMENTS;
            self.add_parts(arguments.len());
        }
        let own = field.into_iter().flat_map(|field| &field.arguments);
        let others = directives
            .iter()
            .flat_map(|directive| &directive.node.arguments);
        for (_name, argument) in own.chain(others) {
            let (mut uses, mut variables) = (0_usize, 0_usize);
            let literal = argument.node.clone().into_const_with(|name| {
                let weight = self.variables.get(name.as_str()).copied().unwrap_or(1);
                uses = uses.saturating_add(1);
                variables = variables.saturating_add(weight);
                Ok::<_, Infallible>(Value::Null)
            });
            let Ok(literal) = literal;
            self.add_parts(uses);
            self.values = self
                .values
                .saturating_add(weight(&literal))
                .saturating_add(variables);
        }
    }
}

/// The variables of `operation` that have a default, with it.
fn defaults(operation: &OperationDefinition) -> impl Iterator<Item = (&Name, &Value)> {
    operation
        .variable_definitions
        .iter()
        .filter_map(|variable| {
            let default = variable.node.default_value.as_ref()?;
            Some((&variable.node.name.node, &default.node))
        })
}

/// The values that `value` holds, itself included.
fn weight(value: &Value) -> usize {
    match value {
        Value::List(items) => sum(items.iter().map(weight)),
        Value::Object(members) => sum(members
            .iter()
            .map(|(name, item)| text_weight(name).saturating_add(weight(item)))),
        Value::String(text) => text_weight(text),
        Value::Enum(name) => text_weight(name),
        Value::Null | Value::Number(_) | Value::Boolean(_) | Value::Binary(_) => 1,
    }
}

const fn text_weight(text: &str) -> usize {
    text.len().div_ceil(TEXT_UNIT).saturating_add(1)
}

/// One for the collection and what its items weigh.
fn sum(items: impl Iterator<Item = usize>) -> usize {
    items.fold(1, usize::saturating_add)
}

#[cfg(test)]
mod tests;
