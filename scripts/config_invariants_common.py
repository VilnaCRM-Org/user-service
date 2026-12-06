"""Shared strict parsers for the Config lockdown invariants (#451)."""

import json
import re
import sys

try:
    import yaml
except ImportError:  # pragma: no cover - exercised only without PyYAML
    print("config_invariants.py: PyYAML is required (python3-yaml)")
    sys.exit(2)

CORS_ENV = "CORS_ALLOW_ORIGIN"
CORS_FAIL_CLOSED = "(?!)"
TRUTHY = {"1", "true", "yes", "on"}
MISSING = "missing file required for invariant check"
DEBUG_MESSAGE = "APP_DEBUG must not be enabled in production configuration"
DEFAULT_PATTERN = re.compile(r"\$\{app_debug:?[-=]\s*['\"]?([^}'\"]*)['\"]?\}")


class UniqueKeyLoader(yaml.SafeLoader):
    """A YAML loader that rejects a duplicate mapping key at any level."""


def _construct_unique_mapping(loader, node, deep=False):
    seen = set()
    for key_node, _ in node.value:
        key = loader.construct_object(key_node, deep=deep)
        if key in seen:
            line = key_node.start_mark.line + 1
            raise ValueError(f"duplicate key '{key}' (line {line})")
        seen.add(key)
    return yaml.SafeLoader.construct_mapping(loader, node, deep=deep)


UniqueKeyLoader.add_constructor(
    yaml.resolver.BaseResolver.DEFAULT_MAPPING_TAG, _construct_unique_mapping
)


def load_strict_yaml(root, name, errors, required=True):
    """Loads a YAML file under root; records an error and returns None."""
    path = root / name
    if not path.is_file():
        if required:
            errors.append(f"{name}: {MISSING}")
        return None
    try:
        with open(path, encoding="utf-8") as handle:
            return yaml.load(handle, Loader=UniqueKeyLoader)
    except (yaml.YAMLError, ValueError) as error:
        errors.append(f"{name}: cannot be parsed strictly: {error}")
        return None


def reject_duplicates(pairs):
    """A json object_pairs_hook that rejects duplicate keys."""
    keys = [key for key, _ in pairs]
    for key in keys:
        if keys.count(key) > 1:
            raise ValueError(f"duplicate key '{key}'")
    return dict(pairs)


def is_truthy(value):
    """Tells whether an APP_DEBUG value, or its shell default, is enabled."""
    text = str(value).strip().strip("'\"").lower()
    if text in TRUTHY:
        return True
    match = DEFAULT_PATTERN.fullmatch(text)
    return bool(match) and match.group(1).strip() in TRUTHY


def as_text(value):
    """Renders a YAML scalar the way a container environment would see it."""
    if isinstance(value, bool):
        return "true" if value else "false"
    return "" if value is None else str(value)


def _copy_string(text, start, out):
    """Copies the JSON string that opens at start; returns the next index."""
    out.append('"')
    i = start + 1
    while i < len(text):
        char = text[i]
        out.append(char)
        i += 1
        if char == "\\" and i < len(text):
            out.append(text[i])
            i += 1
        elif char == '"':
            break
    return i


def _is_trailing_comma(text, index):
    return text[index + 1 :].lstrip().startswith(("}", "]"))


def strip_json5(text):
    """Drops trailing commas; rejects comments outside strings."""
    out = []
    i = 0
    while i < len(text):
        char = text[i]
        if char == '"':
            i = _copy_string(text, i, out)
            continue
        if text.startswith(("//", "/*"), i):
            raise ValueError("comments are not allowed")
        if char != "," or not _is_trailing_comma(text, i):
            out.append(char)
        i += 1
    return "".join(out)


def load_strict_json5(root, name, errors):
    """Loads infection-style JSON5 strictly; None after recording an error."""
    path = root / name
    if not path.is_file():
        errors.append(f"{name}: {MISSING}")
        return None
    try:
        return json.loads(
            strip_json5(path.read_text(encoding="utf-8")),
            object_pairs_hook=reject_duplicates,
        )
    except ValueError as error:
        errors.append(f"{name}: cannot be parsed strictly: {error}")
        return None
