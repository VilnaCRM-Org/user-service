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


def code_outside_literals(text):
    """The PHP source with string literals and comments removed."""
    code, index = [], 0
    while index < len(text):
        if text[index] in "'\"":
            end = _skip_string(text, index)
            # A double-quoted string interpolates $variables, so it stays dynamic.
            dynamic = text[index] == '"' and "$" in text[index:end]
            code.append("$" if dynamic else "''")
            index = end
            continue
        skipped = _skip_comment(text, index)
        if skipped != index:
            index = skipped
            continue
        code.append(text[index])
        index += 1
    return "".join(code)


def _is_static(text, errors, name):
    """Fails when the config could compute or override values at runtime."""
    code = code_outside_literals(text).replace(DECLARE, "", 1)
    if code.lstrip().startswith("<?php"):
        code = code.lstrip()[len("<?php") :]
    if DYNAMIC_PATTERN.search(code):
        errors.append(
            f"{name}: must be a static array (no variables, calls, "
            "concatenation, heredocs or constants other than ::class)"
        )
        return False
    return True


def _block_body(text, errors, name):
    """Returns the body of the single requirements block, or None."""
    if text.count("requirements") != 1:
        errors.append(f"{name}: requirements must be defined exactly once")
        return None
    match = BLOCK_PATTERN.search(text)
    if match is None:
        errors.append(
            f"{name}: requirements must be a literal "
            "'requirements' => [...] block of 'min-*' => <int> entries"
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
    text = path.read_text(encoding="utf-8")
    if not _is_static(text, errors, name):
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
