"""Comment- and string-aware scan of a PHP file; the PHP is never executed."""

import re

# A string kept verbatim in the structure view: no quotes, brackets or escapes,
# so a block written inside a string literal can never look like code.
PLAIN_STRING = re.compile(r"[\w\-./:@ ]*")


def _skip_string(text, index):
    """Returns the index just past the string literal that opens at index."""
    quote = text[index]
    index += 1
    while index < len(text) and text[index] != quote:
        index += 2 if text[index] == "\\" else 1
    return index + 1


def _skip_comment(text, index):
    """Returns the index just past the comment that opens at index, or index."""
    if text.startswith("/*", index):
        end = text.find("*/", index + 2)
        return len(text) if end == -1 else end + 2
    if text.startswith("//", index) or text[index] == "#":
        end = text.find("\n", index)
        return len(text) if end == -1 else end
    return index


def _string_token(literal):
    """How a string literal reads in the static scan; dynamic ones stay visible."""
    # A double-quoted string interpolates $variables and decodes escapes such as
    # \x6d, so its value can differ from its source text: treat it as dynamic.
    if literal[0] == '"' and ("$" in literal or "\\" in literal):
        return "$"
    return "''"


def _structure_token(literal):
    """A plain string as 'value'; any other string as an opaque ''."""
    value = literal[1:-1]
    return f"'{value}'" if PLAIN_STRING.fullmatch(value) else "''"


def scan(text):
    """Returns (code, structure) with comments dropped from both.

    code replaces every string with a placeholder; structure keeps plain
    strings as 'value' and hides the content of every other string.
    """
    code, structure, index = [], [], 0
    while index < len(text):
        if text[index] in "'\"":
            end = _skip_string(text, index)
            code.append(_string_token(text[index:end]))
            structure.append(_structure_token(text[index:end]))
            index = end
            continue
        skipped = _skip_comment(text, index)
        if skipped != index:
            structure.append(" ")
            index = skipped
            continue
        code.append(text[index])
        structure.append(text[index])
        index += 1
    return "".join(code), "".join(structure)
