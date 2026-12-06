#!/usr/bin/env python3
"""Parser-based value invariants for the Config lockdown gate (#451).

Usage: config_invariants.py PROJECT_ROOT

Prints one "<file>: <message>" line per violated invariant and exits non-zero.
It fails closed: a missing parser, an unreadable file or a duplicate key is an
error, never a pass.
"""

import json
import re
import shlex
import sys
from pathlib import Path

try:
    import yaml
except ImportError:  # pragma: no cover - exercised only without PyYAML
    print("config_invariants.py: PyYAML is required (python3-yaml)")
    sys.exit(2)

CORS_ENV = "CORS_ALLOW_ORIGIN"
CORS_ORIGIN_VALUE = f"%env({CORS_ENV})%"
CORS_FAIL_CLOSED = "(?!)"
CORS_PASS_THROUGH = (
    CORS_FAIL_CLOSED,
    "${" + CORS_ENV + "}",
    "${" + CORS_ENV + ":-" + CORS_FAIL_CLOSED + "}",
)
TRUTHY = {"1", "true", "yes", "on"}
PROD_SERVICES = ("php", "app-prod")
PROD_TARGET = "frankenphp_prod"
PROD_STAGES = ("frankenphp_prod", "app_workers")
BASE_STAGE = "frankenphp_base"


class UniqueKeyLoader(yaml.SafeLoader):
    """A YAML loader that rejects a duplicate mapping key at any level."""


def _construct_unique_mapping(loader, node, deep=False):
    seen = set()
    for key_node, _ in node.value:
        key = loader.construct_object(key_node, deep=deep)
        if key in seen:
            raise ValueError(
                f"duplicate key '{key}' (line {key_node.start_mark.line + 1})"
            )
        seen.add(key)
    return yaml.SafeLoader.construct_mapping(loader, node, deep=deep)


UniqueKeyLoader.add_constructor(
    yaml.resolver.BaseResolver.DEFAULT_MAPPING_TAG, _construct_unique_mapping
)


def load_yaml(path):
    """Loads a YAML file, rejecting duplicate keys."""
    with open(path, encoding="utf-8") as handle:
        return yaml.load(handle, Loader=UniqueKeyLoader)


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
    match = re.fullmatch(r"\$\{app_debug:?[-=]\s*['\"]?([^}'\"]*)['\"]?\}", text)
    return bool(match) and match.group(1).strip() in TRUTHY


def as_text(value):
    """Renders a YAML scalar the way a container environment would see it."""
    if isinstance(value, bool):
        return "true" if value else "false"
    return "" if value is None else str(value)


def strip_json5(text):
    """Drops trailing commas; rejects comments outside strings."""
    out = []
    in_string = False
    i = 0
    while i < len(text):
        char = text[i]
        if in_string:
            out.append(char)
            if char == "\\" and i + 1 < len(text):
                out.append(text[i + 1])
                i += 1
            elif char == '"':
                in_string = False
        elif char == '"':
            in_string = True
            out.append(char)
        elif text.startswith(("//", "/*"), i):
            raise ValueError("comments are not allowed")
        elif char == ",":
            rest = text[i + 1 :].lstrip()
            if not rest.startswith(("}", "]")):
                out.append(char)
        else:
            out.append(char)
        i += 1
    return "".join(out)


def check_infection(root, errors):
    """infection.json5: minMsi and minCoveredMsi stay 100."""
    name = "infection.json5"
    path = root / name
    if not path.is_file():
        errors.append(f"{name}: missing file required for invariant check")
        return
    try:
        data = json.loads(
            strip_json5(path.read_text(encoding="utf-8")),
            object_pairs_hook=reject_duplicates,
        )
    except ValueError as error:
        errors.append(f"{name}: cannot be parsed strictly: {error}")
        return
    for key in ("minMsi", "minCoveredMsi"):
        value = data.get(key) if isinstance(data, dict) else None
        number = isinstance(value, (int, float)) and not isinstance(value, bool)
        if not number or value != 100:
            errors.append(f"{name}: {key} must be 100")


def find_allow_origins(node, trail, found):
    """Collects every allow_origin value with its path."""
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "allow_origin":
                found.append((".".join(trail + [str(key)]), value))
            find_allow_origins(value, trail + [str(key)], found)
    elif isinstance(node, list):
        for index, value in enumerate(node):
            find_allow_origins(value, trail + [str(index)], found)


def check_cors_config(root, errors):
    """nelmio_cors.yaml: every allow_origin reads CORS_ALLOW_ORIGIN."""
    name = "config/packages/nelmio_cors.yaml"
    path = root / name
    if not path.is_file():
        errors.append(f"{name}: missing file required for invariant check")
        return
    try:
        document = load_yaml(path)
    except (yaml.YAMLError, ValueError) as error:
        errors.append(f"{name}: cannot be parsed strictly: {error}")
        return
    found = []
    find_allow_origins(document, [], found)
    for where, value in found:
        if "*" in json.dumps(value):
            errors.append(f"{name}: allow_origin must not contain a wildcard ({where})")
        if value != [CORS_ORIGIN_VALUE]:
            errors.append(
                f"{name}: allow_origin must be read from {CORS_ENV} ({where})"
            )
    prod = (
        document.get("when@prod", {}).get("nelmio_cors", {}).get("defaults", {})
        if isinstance(document, dict)
        else {}
    )
    if not isinstance(prod, dict) or prod.get("allow_origin") != [CORS_ORIGIN_VALUE]:
        errors.append(
            f"{name}: when@prod.nelmio_cors.defaults.allow_origin must be "
            f"read from {CORS_ENV}"
        )


def parse_dotenv(path):
    """Returns the (key, value) definitions of a dotenv file in order."""
    entries = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        line = re.sub(r"^export\s+", "", line)
        if "=" not in line:
            continue
        key, value = line.split("=", 1)
        value = value.strip()
        if value[:1] in ("'", '"') and value.count(value[0]) >= 2:
            value = value[1 : value.index(value[0], 1)]
        else:
            value = re.sub(r"\s+#.*$", "", value).strip()
        entries.append((key.strip(), value))
    return entries


def check_dotenv(root, errors):
    """.env: fail-closed CORS default and APP_DEBUG off."""
    name = ".env"
    path = root / name
    if not path.is_file():
        errors.append(f"{name}: missing file required for invariant check")
        return
    entries = parse_dotenv(path)
    cors = [value for key, value in entries if key == CORS_ENV]
    if len(cors) != 1:
        errors.append(
            f"{name}: {CORS_ENV} must be defined exactly once (found {len(cors)})"
        )
    elif cors[0] != CORS_FAIL_CLOSED:
        errors.append(f"{name}: the {CORS_ENV} default must stay fail-closed '(?!)'")
    if any(key == "APP_DEBUG" and is_truthy(value) for key, value in entries):
        errors.append(
            f"{name}: APP_DEBUG must not be enabled in production configuration"
        )


def service_environment(service):
    """Normalises a compose environment (mapping or list) to a dict."""
    environment = service.get("environment") if isinstance(service, dict) else None
    if isinstance(environment, dict):
        return {str(key): as_text(value) for key, value in environment.items()}
    result = {}
    for item in environment or []:
        key, _, value = str(item).partition("=")
        result[key] = value
    return result


def check_compose(root, name, errors):
    """docker-compose files: production services stay in prod mode."""
    path = root / name
    base_file = name == "docker-compose.yml"
    if not path.is_file():
        if base_file:
            errors.append(f"{name}: missing file required for invariant check")
        return
    try:
        document = load_yaml(path)
    except (yaml.YAMLError, ValueError) as error:
        errors.append(f"{name}: cannot be parsed strictly: {error}")
        return
    services = document.get("services") if isinstance(document, dict) else None
    services = services if isinstance(services, dict) else {}
    for service_name, service in services.items():
        environment = service_environment(service)
        prod_service = not base_file or service_name in PROD_SERVICES
        if prod_service and environment.get("APP_ENV", "prod") != "prod":
            errors.append(f"{name}: service {service_name} must run with APP_ENV=prod")
        if is_truthy(environment.get("APP_DEBUG", "")):
            errors.append(
                f"{name}: APP_DEBUG must not be enabled in production configuration"
            )
        origin = environment.get(CORS_ENV)
        if origin is not None and origin not in CORS_PASS_THROUGH:
            errors.append(
                f"{name}: service {service_name} must keep {CORS_ENV} fail-closed or a pass-through"
            )
    if not base_file:
        return
    for service_name in PROD_SERVICES:
        service = services.get(service_name)
        if not isinstance(service, dict):
            errors.append(f"{name}: service {service_name} is required")
            continue
        build = service.get("build")
        if not isinstance(build, dict) or build.get("target") != PROD_TARGET:
            errors.append(
                f"{name}: service {service_name} must build target {PROD_TARGET}"
            )
    app_prod = service_environment(services.get("app-prod"))
    if app_prod.get("APP_ENV") != "prod":
        errors.append(f"{name}: the app-prod service must run with APP_ENV=prod")


def parse_dockerfile(path):
    """Returns {stage: {"parent": name, "env": {key: value}}}."""
    text = re.sub(r"\\[ \t]*\r?\n", " ", path.read_text(encoding="utf-8"))
    stages = {}
    current = None
    for line in text.splitlines():
        stripped = line.strip()
        from_match = re.match(
            r"FROM\s+(?:--\S+\s+)*(\S+)(?:\s+AS\s+(\S+))?", stripped, re.IGNORECASE
        )
        if from_match:
            current = (from_match.group(2) or from_match.group(1)).lower()
            stages[current] = {"parent": from_match.group(1).lower(), "env": []}
        elif current and re.match(r"ENV\s", stripped, re.IGNORECASE):
            stages[current]["env"].extend(parse_env_instruction(stripped[4:]))
    return stages


def parse_env_instruction(body):
    """Parses `K=V K2=V2` and the legacy `K V` forms into pairs."""
    try:
        tokens = shlex.split(body)
    except ValueError:
        return []
    if tokens and "=" not in tokens[0]:
        return [(tokens[0], " ".join(tokens[1:]))]
    return [tuple(token.split("=", 1)) for token in tokens if "=" in token]


def check_dockerfile(root, errors):
    """Dockerfile: the production stages default to APP_ENV=prod."""
    name = "Dockerfile"
    path = root / name
    if not path.is_file():
        errors.append(f"{name}: missing file required for invariant check")
        return
    stages = parse_dockerfile(path)
    base_env = dict(stages.get(BASE_STAGE, {}).get("env", []))
    if base_env.get("APP_ENV") != "prod":
        errors.append(f"{name}: the base image stage must default to APP_ENV=prod")
    for stage in PROD_STAGES:
        if stage not in stages:
            errors.append(f"{name}: stage {stage} is required")
            continue
        for key, value in stages[stage]["env"]:
            if key == "APP_ENV" and value != "prod":
                errors.append(f"{name}: stage {stage} must not set APP_ENV to {value}")
    reachable = set()
    pending = list(PROD_STAGES)
    while pending:
        stage = pending.pop()
        if stage in reachable or stage not in stages:
            continue
        reachable.add(stage)
        pending.append(stages[stage]["parent"])
    for stage in sorted(reachable):
        for key, value in stages[stage]["env"]:
            if key == "APP_DEBUG" and is_truthy(value):
                errors.append(
                    f"{name}: APP_DEBUG must not be enabled in production configuration ({stage})"
                )


def main(argv):
    """Runs every check and prints the violations."""
    if len(argv) != 2:
        print("usage: config_invariants.py PROJECT_ROOT")
        return 2
    root = Path(argv[1])
    errors = []
    check_infection(root, errors)
    check_cors_config(root, errors)
    check_dotenv(root, errors)
    check_compose(root, "docker-compose.yml", errors)
    check_compose(root, "docker-compose.prod.yml", errors)
    check_dockerfile(root, errors)
    for error in errors:
        print(error)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
