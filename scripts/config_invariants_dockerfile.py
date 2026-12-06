"""Production-default invariants for the Dockerfile."""

import re
import shlex

from config_invariants_common import DEBUG_MESSAGE, MISSING, is_truthy

PROD_STAGES = ("frankenphp_prod", "app_workers")
BASE_STAGE = "frankenphp_base"
FROM_PATTERN = re.compile(r"FROM\s+(?:--\S+\s+)*(\S+)(?:\s+AS\s+(\S+))?", re.IGNORECASE)
ENV_PATTERN = re.compile(r"ENV\s", re.IGNORECASE)


def parse_env_instruction(body):
    """Parses `K=V K2=V2` and the legacy `K V` forms into pairs."""
    try:
        tokens = shlex.split(body)
    except ValueError:
        return []
    if tokens and "=" not in tokens[0]:
        return [(tokens[0], " ".join(tokens[1:]))]
    return [tuple(token.split("=", 1)) for token in tokens if "=" in token]


def parse_dockerfile(path):
    """Returns {stage: {"parent": name, "env": [(key, value)]}}."""
    text = re.sub(r"\\[ \t]*\r?\n", " ", path.read_text(encoding="utf-8"))
    stages = {}
    current = None
    for line in text.splitlines():
        stripped = line.strip()
        from_match = FROM_PATTERN.match(stripped)
        if from_match:
            current = (from_match.group(2) or from_match.group(1)).lower()
            stages[current] = {"parent": from_match.group(1).lower(), "env": []}
        elif current and ENV_PATTERN.match(stripped):
            stages[current]["env"].extend(parse_env_instruction(stripped[4:]))
    return stages


def reachable_stages(stages):
    """The production stages and every stage they build upon."""
    reachable = set()
    pending = list(PROD_STAGES)
    while pending:
        stage = pending.pop()
        if stage in reachable or stage not in stages:
            continue
        reachable.add(stage)
        pending.append(stages[stage]["parent"])
    return reachable


def _check_base_stage(stages, errors):
    base_env = dict(stages.get(BASE_STAGE, {}).get("env", []))
    if base_env.get("APP_ENV") != "prod":
        errors.append("Dockerfile: the base image stage must default to APP_ENV=prod")


def _check_stage_app_env(stages, errors):
    for stage in PROD_STAGES:
        if stage not in stages:
            errors.append(f"Dockerfile: stage {stage} is required")
            continue
        for key, value in stages[stage]["env"]:
            if key == "APP_ENV" and value != "prod":
                errors.append(
                    f"Dockerfile: stage {stage} must not set APP_ENV to {value}"
                )


def _check_stage_debug(stages, errors):
    for stage in sorted(reachable_stages(stages)):
        for key, value in stages[stage]["env"]:
            if key == "APP_DEBUG" and is_truthy(value):
                errors.append(f"Dockerfile: {DEBUG_MESSAGE} ({stage})")


def check_dockerfile(root, errors):
    """Dockerfile: the production stages default to APP_ENV=prod."""
    path = root / "Dockerfile"
    if not path.is_file():
        errors.append(f"Dockerfile: {MISSING}")
        return
    stages = parse_dockerfile(path)
    _check_base_stage(stages, errors)
    _check_stage_app_env(stages, errors)
    _check_stage_debug(stages, errors)
