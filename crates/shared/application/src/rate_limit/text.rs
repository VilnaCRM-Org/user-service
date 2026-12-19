//! Small text helpers of the request inspection: percent-decoding and form bodies, as PHP's
//! `rawurldecode` and `parse_str` read them.

/// The path with every `%XX` decoded (PHP `rawurldecode`: `+` stays a plus). A sequence that is
/// not two hex digits stays as it is.
#[must_use]
pub fn percent_decode(text: &str) -> String {
    String::from_utf8_lossy(&decode_bytes(text.as_bytes(), false)).into_owned()
}

fn decode_bytes(input: &[u8], plus_is_space: bool) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut rest = input;
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte == b'%'
            && let Some((high, low)) = hex_pair(rest)
        {
            output.push(high.wrapping_mul(16).wrapping_add(low));
            rest = rest.get(2..).unwrap_or_default();
        } else if byte == b'+' && plus_is_space {
            output.push(b' ');
        } else {
            output.push(byte);
        }
    }
    output
}

fn hex_pair(bytes: &[u8]) -> Option<(u8, u8)> {
    let digit = |byte: &u8| {
        char::from(*byte)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
    };
    Some((digit(bytes.first()?)?, digit(bytes.get(1)?)?))
}

/// The `name=value` pairs of a URL-encoded string (a query string or a form body), decoded, in
/// order. A pair without `=` has an empty value.
#[must_use]
pub fn form_pairs(text: &str) -> Vec<(String, String)> {
    text.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (form_decode(name), form_decode(value))
        })
        .collect()
}

fn form_decode(text: &str) -> String {
    String::from_utf8_lossy(&decode_bytes(text.as_bytes(), true)).into_owned()
}

/// The first value of `name` in a URL-encoded string.
#[must_use]
pub fn form_value(text: &str, name: &str) -> Option<String> {
    form_pairs(text)
        .into_iter()
        .find_map(|(key, value)| (key == name).then_some(value))
}

/// The alphabet of standard base64, in the order of the values 0 to 63.
const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The bytes of standard base64 text (`+` and `/`, optional `=` padding), or `None` for a
/// character outside the alphabet, misplaced padding or a length no base64 text has.
#[must_use]
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let stem = text.trim_end_matches('=');
    if text.len().checked_sub(stem.len())? > 2 || stem.len().rem_euclid(4) == 1 {
        return None;
    }
    let values = stem
        .chars()
        .map(|character| u8::try_from(ALPHABET.find(character)?).ok())
        .collect::<Option<Vec<u8>>>()?;
    let mut bytes = Vec::with_capacity(values.len());
    for group in values.chunks(4) {
        let mut accumulator = 0_u32;
        for value in group {
            accumulator = accumulator
                .checked_mul(64)?
                .checked_add(u32::from(*value))?;
        }
        let missing = u32::try_from(4_usize.checked_sub(group.len())?).ok()?;
        accumulator = accumulator.checked_mul(64_u32.checked_pow(missing)?)?;
        bytes.extend(
            accumulator
                .to_be_bytes()
                .iter()
                .skip(1)
                .take(group.len().saturating_sub(1)),
        );
    }
    Some(bytes)
}

#[cfg(test)]
mod tests;
