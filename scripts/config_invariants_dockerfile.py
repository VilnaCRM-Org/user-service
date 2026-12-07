"""Production-default invariants for the Dockerfile."""

import re
import shlex

from config_invariants_common import MISSING
from config_invariants_dockerfile_env import (
    LITERAL_DOLLAR,
    check_effective,
    effective_env,
)

PROD_STAGES = ("frankenphp_prod", "app_workers")
BASE_STAGE = "frankenphp_base"
FROM_PATTERN = re.compile(r"FROM\s+(?:--\S+\s+)*(\S+)(?:\s+AS\s+(\S+))?", re.IGNORECASE)
ENV_PATTERN = re.compile(r"ENV\s", re.IGNORECASE)
ARG_PATTERN = re.compile(r"ARG\s", re.IGNORECASE)


def _escape_step(body, index, quote):
    """(text, next index) for the character at index in the given quote state."""
    char = body[index]
    if quote != "'" and body.startswith("\\$", index):
        return LITERAL_DOLLAR, index + 2
    if quote == "'" and char == "$":
        return LITERAL_DOLLAR, index + 1
    return char, index + 1


def protect_literal_dollars(body):
    """Marks each `$` Docker keeps literally before shlex drops the quotes."""
    out, index, quote = [], 0, None
    while index < len(body):
        char = body[index]
        if char in "'\"" and quote in (None, char):
            quote = None if quote else char
        text, index = _escape_step(body, index, quote)
        out.append(text)
    return "".join(out)


def parse_env_instruction(body):
    """Parses `K=V K2=V2` and the legacy `K V` forms into pairs."""
    try:
        tokens = shlex.split(protect_literal_dollars(body))
    except ValueError:
        return []
    if tokens and "=" not in tokens[0]:
        return [(tokens[0], " ".join(tokens[1:]))]
    return [tuple(token.split("=", 1)) for token in tokens if "=" in token]


def parse_arg_names(body):
    """Names declared by an ARG instruction (`ARG A=1 B`)."""
    try:
        tokens = shlex.split(body)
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
