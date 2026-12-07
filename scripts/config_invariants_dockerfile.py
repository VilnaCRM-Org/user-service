"""Production-default invariants for the Dockerfile."""

import re
import unicodedata

from config_invariants_common import MISSING
from config_invariants_dockerfile_env import (
    LITERAL_DOLLAR,
    RESERVED,
    UNRESOLVABLE,
    check_effective,
    effective_env,
    reference_marker,
)

PROD_STAGES = ("frankenphp_prod", "app_workers")
BASE_STAGE = "frankenphp_base"
FROM_PATTERN = re.compile(r"FROM\s+(?:--\S+\s+)*(\S+)(?:\s+AS\s+(\S+))?", re.IGNORECASE)
ENV_PATTERN = re.compile(r"ENV\s", re.IGNORECASE)
ARG_PATTERN = re.compile(r"ARG\s", re.IGNORECASE)


def _plain(char):
    """A character as read; a reserved marker character fails closed."""
    return UNRESOLVABLE if char in RESERVED else char


def _literal(char):
    """A character Docker keeps as is; a kept `$` is never a reference."""
    return LITERAL_DOLLAR if char == "$" else _plain(char)


def _is_digit(char):
    return unicodedata.category(char) == "Nd"


def _name_end(body, start):
    """End of a name as Docker reads it: Unicode letters, digits and `_`."""
    end = start
    while end < len(body) and (
        body[end] == "_" or body[end].isalpha() or _is_digit(body[end])
    ):
        end += 1
    return end


def _single_quoted(body, index, word):
    """Single quotes: everything up to the closing quote is literal."""
    end = body.find("'", index + 1)
    if end < 0:
        raise ValueError("unterminated single quote")
    word.extend(_literal(char) for char in body[index + 1 : end])
    return end + 1


def _reference(body, index, word):
    """An expandable `$` at index: marks the reference Docker reads there.

    Only `$NAME` and `${NAME}` are marked; positional and special parameters,
    modifiers such as `${NAME:-x}` and a bare `$` become UNRESOLVABLE.
    """
    braced = body.startswith("{", index + 1)
    start = index + 2 if braced else index + 1
    end = _name_end(body, start)
    closed = not braced or body.startswith("}", end)
    if end > start and not _is_digit(body[start]) and closed:
        word.append(reference_marker(body[start:end]))
        return end + 1 if braced else end
    word.append(UNRESOLVABLE)
    return index + 1


def _double_quoted(body, index, word):
    """Double quotes: a backslash escapes only `"`, `$` and itself."""
    index += 1
    while index < len(body) and body[index] != '"':
        if body[index] == "\\" and body[index + 1 : index + 2] in ('"', "$", "\\"):
            word.append(_literal(body[index + 1]))
            index += 2
        elif body[index] == "$":
            index = _reference(body, index, word)
        else:
            word.append(_plain(body[index]))
            index += 1
    if index >= len(body):
        raise ValueError("unterminated double quote")
    return index + 1


def _word_step(body, index, word):
    """Appends the next piece of an unquoted word; returns the next index."""
    char = body[index]
    if char == "'":
        return _single_quoted(body, index, word)
    if char == '"':
        return _double_quoted(body, index, word)
    if char == "$":
        return _reference(body, index, word)
    if char == "\\" and index + 1 < len(body):
        word.append(_literal(body[index + 1]))
        return index + 2
    word.append(_plain(char))
    return index + 1


def split_words(body):
    """Splits an instruction body into words with Docker's quoting rules.

    A `$` that Docker keeps literally (inside single quotes or escaped) is
    replaced by LITERAL_DOLLAR so it is never resolved as a reference.
    """
    words, word, index = [], None, 0
    while index < len(body):
        if body[index].isspace():
            if word is not None:
                words.append("".join(word))
            word, index = None, index + 1
            continue
        word = [] if word is None else word
        index = _word_step(body, index, word)
    if word is not None:
        words.append("".join(word))
    return words


def parse_env_instruction(body):
    """Parses `K=V K2=V2` and the legacy `K V` forms into pairs."""
    try:
        tokens = split_words(body)
    except ValueError:
        return []
    if tokens and "=" not in tokens[0]:
        return [(tokens[0], " ".join(tokens[1:]))]
    return [tuple(token.split("=", 1)) for token in tokens if "=" in token]


def parse_arg_names(body):
    """Names declared by an ARG instruction (`ARG A=1 B`)."""
    try:
        tokens = split_words(body)
    except ValueError:
        return []
    return [token.split("=", 1)[0] for token in tokens]


def _record_instruction(stage, stripped):
    if ENV_PATTERN.match(stripped):
        stage["ops"].append(("ENV", parse_env_instruction(stripped[4:])))
    elif ARG_PATTERN.match(stripped):
        stage["ops"].extend(("ARG", name) for name in parse_arg_names(stripped[4:]))


def parse_dockerfile(path):
    """Returns {stage: {"parent": name, "ops": [("ENV", pairs) | ("ARG", name)]}}."""
    text = re.sub(r"\\[ \t]*\r?\n", " ", path.read_text(encoding="utf-8"))
    stages = {}
    current = None
    for line in text.splitlines():
        stripped = line.strip()
        from_match = FROM_PATTERN.match(stripped)
        if from_match:
            current = (from_match.group(2) or from_match.group(1)).lower()
            stages[current] = {"parent": from_match.group(1).lower(), "ops": []}
        elif current:
            _record_instruction(stages[current], stripped)
    return stages


def _check_base_stage(stages, errors):
    env, _ = effective_env(stages, BASE_STAGE)
    if env.get("APP_ENV") != "prod":
        errors.append("Dockerfile: the base image stage must default to APP_ENV=prod")


def _check_stages(stages, errors):
    for stage in PROD_STAGES:
        if stage not in stages:
            errors.append(f"Dockerfile: stage {stage} is required")
            continue
        check_effective(stages, stage, errors)


def check_dockerfile(root, errors):
    """Dockerfile: the production stages default to APP_ENV=prod."""
    path = root / "Dockerfile"
    if not path.is_file():
        errors.append(f"Dockerfile: {MISSING}")
        return
    stages = parse_dockerfile(path)
    _check_base_stage(stages, errors)
    _check_stages(stages, errors)
