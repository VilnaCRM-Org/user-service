"""Static phpinsights threshold invariants; the PHP files are never executed."""

import re

from config_invariants_common import MISSING

CONFIGS = (("phpinsights.php", 94), ("phpinsights-tests.php", 95))
KEYS = ("min-quality", "min-complexity", "min-architecture", "min-style")
BLOCK_PATTERN = re.compile(r"'requirements'\s*=>\s*\[([^\[\]]*)\]")
ENTRY_PATTERN = re.compile(r"\s*'(min-[a-z]+)'\s*=>\s*(0|[1-9][0-9]*)\s*")
DECLARE = "declare(strict_types=1);"
# Outside strings and comments the file must stay a static array: no variables,
# calls, concatenation, heredocs, backticks or constants other than ::class.
DYNAMIC_PATTERN = re.compile(r"[$(.`]|<<<|::(?!class\b)")
# A string kept verbatim in the structure view: no quotes, brackets or escapes,
# so a block written inside a string literal can never look like code.
PLAIN_STRING = re.compile(r"[\w\-./:@ ]*")
RETURN_PATTERN = re.compile(r"\breturn\s*\[")
# Before the returned array only the open tag, the strict-types declaration and
# use imports may appear; after it, only the terminating semicolon.
PREAMBLE_PATTERN = re.compile(
    r"\s*<\?php\s*(?:declare\(strict_types=1\);\s*)?"
    r"(?:use\s+[A-Za-z_\\][\w\\]*(?:\s+as\s+\w+)?\s*;\s*)*"
)
TAIL_PATTERN = re.compile(r"\s*;\s*")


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


def _is_static(code, errors, name):
    """Fails when the config could compute or override values at runtime."""
    code = code.replace(DECLARE, "", 1)
    if code.lstrip().startswith("<?php"):
        code = code.lstrip()[len("<?php") :]
    if DYNAMIC_PATTERN.search(code):
        errors.append(
            f"{name}: must be a static array (no variables, calls, "
            "concatenation, heredocs, escaped or interpolated strings "
            "or constants other than ::class)"
        )
        return False
    return True


def _returned_array(text):
    """(start, end) of the body of the single `return [...]` array, or None."""
    match = RETURN_PATTERN.search(text)
    if match is None or not PREAMBLE_PATTERN.fullmatch(text, 0, match.start()):
        return None
    depth = 0
    for index in range(match.end() - 1, len(text)):
        depth += {"[": 1, "]": -1}.get(text[index], 0)
        if depth == 0:
            # The array must be the whole return expression: no ternary,
            # operator or second statement may follow it.
            if TAIL_PATTERN.fullmatch(text, index + 1):
                return match.end(), index
            return None
    return None


def _is_top_level(text, span, position):
    """True when position sits directly inside the returned array."""
    start, end = span
    if not start <= position < end:
        return False
    between = text[start:position]
    return between.count("[") == between.count("]")


def _ends_cleanly(text, end):
    """True when the block's value is followed only by `,` or the closing `]`."""
    rest = text[end:].lstrip()
    return rest[:1] in (",", "]")


def _block_body(text, errors, name):
    """Returns the body of the single top-level requirements block, or None."""
    if text.count("requirements") != 1:
        errors.append(f"{name}: requirements must be defined exactly once")
        return None
    match = BLOCK_PATTERN.search(text)
    span = _returned_array(text)
    if (
        match is None
        or span is None
        or not _is_top_level(text, span, match.start())
        or not _ends_cleanly(text, match.end())
    ):
        errors.append(
            f"{name}: requirements must be a literal top-level "
            "'requirements' => [...] block of 'min-*' => <int> entries "
            "in the single returned array, and that array must be the "
            "whole return expression"
        )
        return None
    return match.group(1)


def _parse_entries(body, errors, name):
    """Parses the block body into (key, int) entries; None on any foreign token."""
    parts = body.strip().removesuffix(",").split(",")
    entries = []
    for part in parts:
        match = ENTRY_PATTERN.fullmatch(part)
        if match is None or match.group(1) not in KEYS:
            errors.append(
                f"{name}: requirements may only hold literal "
                "'min-quality', 'min-complexity', 'min-architecture' and "
                "'min-style' integer entries"
            )
            return None
        entries.append((match.group(1), int(match.group(2))))
    return entries


def _check_entries(entries, minimums, text, errors, name):
    if sum(text.count(key) for key in KEYS) != len(entries):
        errors.append(f"{name}: min-* keys must appear only inside requirements")
    for key in KEYS:
        values = [value for found, value in entries if found == key]
        if len(values) != 1:
            errors.append(f"{name}: {key} must be defined exactly once")
        for value in values:
            if value < minimums[key]:
                errors.append(
                    f"{name}: {key} must not be lowered "
                    f"(minimum {minimums[key]}, found {value})"
                )


def check_phpinsights_file(root, name, complexity, errors):
    """One phpinsights config: literal requirements at or above the minimums."""
    path = root / name
    if not path.is_file():
        errors.append(f"{name}: {MISSING} (phpinsights thresholds)")
        return
    # Comments are dropped and non-plain strings hidden first, so a block that
    # only exists in a comment or inside a string literal never counts.
    code, text = scan(path.read_text(encoding="utf-8"))
    if not _is_static(code, errors, name):
        return
    body = _block_body(text, errors, name)
    entries = _parse_entries(body, errors, name) if body is not None else None
    if entries is None:
        return
    minimums = dict.fromkeys(KEYS, 100)
    minimums["min-complexity"] = complexity
    _check_entries(entries, minimums, text, errors, name)


def check_phpinsights(root, errors):
    """phpinsights thresholds: complexity 94/95, everything else 100."""
    for name, complexity in CONFIGS:
        check_phpinsights_file(root, name, complexity, errors)
