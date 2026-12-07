"""Quality-threshold and CORS invariants: infection, nelmio_cors, .env."""

import json
import re

from config_invariants_common import (
    CORS_ENV,
    CORS_FAIL_CLOSED,
    DEBUG_MESSAGE,
    MISSING,
    is_disabled,
    load_strict_json5,
    load_strict_yaml,
)

CORS_ORIGIN_VALUE = f"%env({CORS_ENV})%"
CORS_FILE = "config/packages/nelmio_cors.yaml"


def _is_number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def check_infection(root, errors):
    """infection.json5: minMsi and minCoveredMsi stay 100."""
    name = "infection.json5"
    data = load_strict_json5(root, name, errors)
    if data is None:
        return
    for key in ("minMsi", "minCoveredMsi"):
        value = data.get(key) if isinstance(data, dict) else None
        if not _is_number(value) or value != 100:
            errors.append(f"{name}: {key} must be 100")


def find_allow_origins(node, trail, found):
    """Collects every allow_origin value with its path."""
    if isinstance(node, dict):
        children = node.items()
    elif isinstance(node, list):
        children = enumerate(node)
    else:
        return
    for key, value in children:
        if key == "allow_origin":
            found.append((".".join(trail + [str(key)]), value))
        find_allow_origins(value, trail + [str(key)], found)


def _check_origin_values(found, errors):
    for where, value in found:
        if "*" in json.dumps(value):
            errors.append(
                f"{CORS_FILE}: allow_origin must not contain a wildcard ({where})"
            )
        if value != [CORS_ORIGIN_VALUE]:
            errors.append(
                f"{CORS_FILE}: allow_origin must be read from {CORS_ENV} ({where})"
            )


def _prod_defaults(document):
    if not isinstance(document, dict):
        return {}
    prod = document.get("when@prod")
    cors = prod.get("nelmio_cors") if isinstance(prod, dict) else None
    defaults = cors.get("defaults") if isinstance(cors, dict) else None
    return defaults if isinstance(defaults, dict) else {}


def check_cors_config(root, errors):
    """nelmio_cors.yaml: every allow_origin reads CORS_ALLOW_ORIGIN."""
    document = load_strict_yaml(root, CORS_FILE, errors)
    if document is None:
        return
    found = []
    find_allow_origins(document, [], found)
    _check_origin_values(found, errors)
    if _prod_defaults(document).get("allow_origin") != [CORS_ORIGIN_VALUE]:
        errors.append(
            f"{CORS_FILE}: when@prod.nelmio_cors.defaults.allow_origin must be "
            f"read from {CORS_ENV}"
        )


DOTENV_VALUE = re.compile(r"""(?:'([^']*)'|"([^"\\$]*)"|([^\s'"#\\$]*))(?:\s+\#.*)?""")


def _dotenv_value(raw):
    """The literal of one complete dotenv value, or None when it is not simple."""
    match = DOTENV_VALUE.fullmatch(raw.strip())
    if match is None:
        return None
    return next(group for group in match.groups() if group is not None)


def parse_dotenv(path):
    """Returns the (key, value) definitions of a dotenv file in order.

    The value is None when the right-hand side is not one complete literal.
    """
    entries = []
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = re.sub(r"^export\s+", "", raw.strip())
        if line.startswith("#") or "=" not in line:
            continue
        key, value = line.split("=", 1)
        entries.append((key.strip(), _dotenv_value(value)))
    return entries


def _check_dotenv_cors(entries, errors):
    cors = [value for key, value in entries if key == CORS_ENV]
    if len(cors) != 1:
        errors.append(
            f".env: {CORS_ENV} must be defined exactly once (found {len(cors)})"
        )
    elif cors[0] != CORS_FAIL_CLOSED:
        errors.append(f".env: the {CORS_ENV} default must stay fail-closed '(?!)'")


def check_dotenv(root, errors):
    """.env: fail-closed CORS default and APP_DEBUG off."""
    path = root / ".env"
    if not path.is_file():
        errors.append(f".env: {MISSING}")
        return
    entries = parse_dotenv(path)
    _check_dotenv_cors(entries, errors)
    if any(
        key == "APP_DEBUG" and (value is None or not is_disabled(value))
        for key, value in entries
    ):
        errors.append(f".env: {DEBUG_MESSAGE}")
