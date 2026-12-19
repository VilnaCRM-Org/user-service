//! The message syntax of the catalogues: the subset of ICU `MessageFormat` that the PHP texts use.
//!
//! A message is text with `{name}` placeholders (spaces inside the braces are allowed) and
//! `{name, plural, one {# user} other {# users}}` selections, where `#` stands for the number.
//! An apostrophe quotes a brace (`'{'`) and `''` is an apostrophe; any other apostrophe is itself.

use std::iter::Peekable;
use std::str::Chars;

use shared_domain::{Arg, Locale};

/// A message that does not follow the syntax.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid message `{source_text}`: {reason}")]
pub struct MessageSyntaxError {
    /// The rejected message.
    pub source_text: String,
    /// What is wrong with it.
    pub reason: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Text(String),
    Placeholder(String),
    Number,
    Plural { argument: String, cases: Vec<Case> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Case {
    selector: String,
    body: Vec<Node>,
}

/// A parsed message, ready to be filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    nodes: Vec<Node>,
}

impl Message {
    /// Parses `source`.
    ///
    /// # Errors
    ///
    /// Returns [`MessageSyntaxError`] for an unclosed or unmatched brace, a selection that is not
    /// `plural`, and a selection without cases.
    pub fn parse(source: &str) -> Result<Self, MessageSyntaxError> {
        let mut parser = Parser {
            chars: source.chars().peekable(),
        };
        parser
            .nodes(false)
            .map(|nodes| Self { nodes })
            .map_err(|reason| MessageSyntaxError {
                source_text: source.to_owned(),
                reason,
            })
    }

    /// The text of the message in `locale`; a placeholder without an argument stays as written.
    #[must_use]
    pub fn format(&self, locale: Locale, args: &[(&str, Arg)]) -> String {
        let mut out = String::new();
        render(&self.nodes, locale, args, None, &mut out);
        out
    }
}

struct Parser<'a> {
    chars: Peekable<Chars<'a>>,
}

type Syntax<T> = Result<T, &'static str>;

impl Parser<'_> {
    /// Nodes up to the end of the text, or up to the closing brace of a plural case when `in_case`;
    /// only a case has a number to show with `#`.
    fn nodes(&mut self, in_case: bool) -> Syntax<Vec<Node>> {
        let mut nodes = Vec::new();
        let mut text = String::new();
        while let Some(character) = self.chars.next() {
            match character {
                '\'' => self.quote(&mut text),
                '}' if in_case => return Ok(finish(nodes, text)),
                '}' => return Err("unmatched closing brace"),
                '{' => {
                    nodes.push(Node::Text(std::mem::take(&mut text)));
                    nodes.push(self.argument()?);
                }
                '#' if in_case => {
                    nodes.push(Node::Text(std::mem::take(&mut text)));
                    nodes.push(Node::Number);
                }
                other => text.push(other),
            }
        }
        if in_case {
            return Err("unclosed brace");
        }
        Ok(finish(nodes, text))
    }

    /// After an apostrophe: `''` is one, a brace starts quoted text, anything else is literal.
    fn quote(&mut self, text: &mut String) {
        match self.chars.peek().copied() {
            Some('\'') => {
                self.chars.next();
                text.push('\'');
            }
            Some('{' | '}') => self.quoted(text),
            _ => text.push('\''),
        }
    }

    fn quoted(&mut self, text: &mut String) {
        while let Some(character) = self.chars.next() {
            match character {
                '\'' if self.chars.peek() == Some(&'\'') => {
                    self.chars.next();
                    text.push('\'');
                }
                '\'' => return,
                other => text.push(other),
            }
        }
    }

    /// After an opening brace: `name}` or `name, plural, cases}`.
    fn argument(&mut self) -> Syntax<Node> {
        let (name, ended_by) = self.word(&[',', '}'])?;
        if ended_by == '}' {
            return Ok(Node::Placeholder(name));
        }
        let (kind, _) = self.word(&[','])?;
        if kind != "plural" {
            return Err("only plural selections are supported");
        }
        let cases = self.cases()?;
        Ok(Node::Plural {
            argument: name,
            cases,
        })
    }

    /// The trimmed text up to one of `ends`, and the end that stopped it.
    fn word(&mut self, ends: &[char]) -> Syntax<(String, char)> {
        let mut word = String::new();
        for character in self.chars.by_ref() {
            if ends.contains(&character) {
                return Ok((word.trim().to_owned(), character));
            }
            word.push(character);
        }
        Err("unclosed brace")
    }

    fn cases(&mut self) -> Syntax<Vec<Case>> {
        let mut cases = Vec::new();
        loop {
            self.skip_spaces();
            if self.chars.peek() == Some(&'}') {
                self.chars.next();
                break;
            }
            let (selector, _) = self.word(&['{'])?;
            let body = self.nodes(true)?;
            cases.push(Case { selector, body });
        }
        if cases.is_empty() {
            return Err("a selection needs at least one case");
        }
        Ok(cases)
    }

    fn skip_spaces(&mut self) {
        while self
            .chars
            .next_if(|character| character.is_whitespace())
            .is_some()
        {}
    }
}

fn finish(mut nodes: Vec<Node>, text: String) -> Vec<Node> {
    nodes.push(Node::Text(text));
    nodes.retain(|node| !matches!(node, Node::Text(text) if text.is_empty()));
    nodes
}

fn render(
    nodes: &[Node],
    locale: Locale,
    args: &[(&str, Arg)],
    number: Option<i64>,
    out: &mut String,
) {
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(text),
            Node::Placeholder(name) => out.push_str(&placeholder(name, locale, args)),
            Node::Number => out.push_str(&group(number.unwrap_or_default(), locale)),
            Node::Plural { argument, cases } => plural(argument, cases, locale, args, out),
        }
    }
}

fn placeholder(name: &str, locale: Locale, args: &[(&str, Arg)]) -> String {
    match lookup(name, args) {
        Some(Arg::Text(text)) => text.clone(),
        Some(Arg::Number(value)) => group(*value, locale),
        None => format!("{{{name}}}"),
    }
}

fn lookup<'a>(name: &str, args: &'a [(&str, Arg)]) -> Option<&'a Arg> {
    args.iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, value)| value)
}

fn plural(argument: &str, cases: &[Case], locale: Locale, args: &[(&str, Arg)], out: &mut String) {
    let Some(value) = lookup(argument, args).and_then(number_of) else {
        return;
    };
    let exact = format!("={value}");
    let chosen = cases
        .iter()
        .find(|case| case.selector == exact)
        .or_else(|| {
            cases
                .iter()
                .find(|case| case.selector == category(locale, value))
        })
        .or_else(|| cases.iter().find(|case| case.selector == "other"));
    if let Some(case) = chosen {
        render(&case.body, locale, args, Some(value), out);
    }
}

fn number_of(arg: &Arg) -> Option<i64> {
    match arg {
        Arg::Number(value) => Some(*value),
        Arg::Text(text) => text.trim().parse().ok(),
    }
}

/// The CLDR plural category of an integer.
const fn category(locale: Locale, value: i64) -> &'static str {
    let magnitude = value.unsigned_abs();
    match locale {
        Locale::En if magnitude == 1 => "one",
        Locale::En => "other",
        Locale::Uk => ukrainian_category(magnitude % 10, magnitude % 100),
    }
}

const fn ukrainian_category(last: u64, last_two: u64) -> &'static str {
    match (last, last_two) {
        (1, remainder) if remainder != 11 => "one",
        (2..=4, remainder) if !matches!(remainder, 12..=14) => "few",
        _ => "many",
    }
}

/// A number with the digit grouping of the language.
fn group(value: i64, locale: Locale) -> String {
    let separator = match locale {
        Locale::En => ',',
        Locale::Uk => '\u{a0}',
    };
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && digits.len().saturating_sub(index) % 3 == 0 {
            grouped.push(separator);
        }
        grouped.push(digit);
    }
    if value < 0 {
        grouped.insert(0, '-');
    }
    grouped
}

#[cfg(test)]
mod tests;
