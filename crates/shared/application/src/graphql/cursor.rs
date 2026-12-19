//! Offset cursors of API Platform: the base64 of the decimal offset of an item.

use crate::http::Problem;
use axum::http::StatusCode;

/// Items of a page when neither `first` nor `last` is given.
pub const DEFAULT_PAGE_SIZE: u64 = 30;
/// Most items of a page.
pub const MAX_PAGE_SIZE: u64 = 100;

/// The base64 alphabet.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// The padding of an incomplete group of four symbols.
const PAD: char = '=';

/// The arguments of a cursor connection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageArgs {
    /// The first n items.
    pub first: Option<i32>,
    /// The last n items.
    pub last: Option<i32>,
    /// Items before this cursor.
    pub before: Option<String>,
    /// Items after this cursor.
    pub after: Option<String>,
}

/// The half-open range of positions `start..end` of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// Position of the first item.
    pub start: u64,
    /// Position after the last item.
    pub end: u64,
}

impl Window {
    /// The number of items.
    #[must_use]
    pub const fn len(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }

    /// Whether the page has no item.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The cursor of the item at `offset`: the decimal digits of the offset in padded base64.
///
/// The codec works with whole-number arithmetic: a group of three bytes is a number below 2^24 and
/// each symbol is one digit of its base-64 form.
#[must_use]
pub fn encode(offset: u64) -> String {
    const PLACES: [u32; 4] = [262_144, 4_096, 64, 1];
    let digits = offset.to_string();
    let mut encoded = String::new();
    for chunk in digits.as_bytes().chunks(3) {
        let group = chunk
            .iter()
            .chain([0_u8, 0, 0].iter())
            .take(3)
            .fold(0_u32, |number, byte| {
                number.saturating_mul(256).saturating_add(u32::from(*byte))
            });
        for (index, place) in PLACES.iter().enumerate() {
            if index <= chunk.len() {
                let sextet = group.checked_div(*place).unwrap_or(0).checked_rem(64);
                let symbol = sextet.and_then(|sextet| ALPHABET.get(usize::try_from(sextet).ok()?));
                encoded.push(char::from(symbol.copied().unwrap_or(b'A')));
            } else {
                encoded.push(PAD);
            }
        }
    }
    encoded
}

/// The offset a cursor names, or `None` when it is not the cursor of an offset.
///
/// `pending` holds the bits of the symbols read that make no whole byte yet, `held` their count.
#[must_use]
pub fn decode(cursor: &str) -> Option<u64> {
    let mut pending: u32 = 0;
    let mut held: u32 = 0;
    let mut text = Vec::new();
    for symbol in cursor.trim_end_matches(PAD).bytes() {
        let value = ALPHABET.iter().position(|candidate| *candidate == symbol)?;
        pending = pending
            .saturating_mul(64)
            .saturating_add(u32::try_from(value).ok()?);
        held = held.saturating_add(6);
        if held >= 8 {
            held = held.saturating_sub(8);
            let scale = 2_u32.pow(held);
            text.push(u8::try_from(pending.checked_div(scale)?).ok()?);
            pending = pending.checked_rem(scale)?;
        }
    }
    // `parse` alone would also take a sign, and rejects the empty text.
    text.iter()
        .all(u8::is_ascii_digit)
        .then(|| String::from_utf8(text).ok()?.parse().ok())
        .flatten()
}

fn invalid() -> Problem {
    Problem::new(StatusCode::BAD_REQUEST).with_detail("The cursor is invalid.")
}

fn size(value: i32) -> Result<u64, Problem> {
    u64::try_from(value)
        .map(|size| size.min(MAX_PAGE_SIZE))
        .map_err(|_negative| {
            Problem::new(StatusCode::BAD_REQUEST)
                .with_detail("first and last must not be negative.")
        })
}

/// The window of `args` over a collection of `total` items: `after` and `before` bound it,
/// `first` keeps its head and `last` its tail; without either, the first
/// [`DEFAULT_PAGE_SIZE`] items.
///
/// # Errors
///
/// The 400 problem when a cursor is not valid or a size is negative.
pub fn window(args: &PageArgs, total: u64) -> Result<Window, Problem> {
    let mut start = match &args.after {
        Some(cursor) => decode(cursor).ok_or_else(invalid)?.saturating_add(1),
        None => 0,
    };
    let mut end = match &args.before {
        Some(cursor) => decode(cursor).ok_or_else(invalid)?,
        None => total,
    }
    .min(total);
    start = start.min(end);
    if let Some(first) = args.first {
        end = end.min(start.saturating_add(size(first)?));
    } else if args.last.is_none() {
        end = end.min(start.saturating_add(DEFAULT_PAGE_SIZE));
    }
    if let Some(last) = args.last {
        start = start.max(end.saturating_sub(size(last)?));
    }
    Ok(Window { start, end })
}

#[cfg(test)]
mod tests;
