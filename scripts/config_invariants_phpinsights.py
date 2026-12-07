"""Static phpinsights threshold invariants; the PHP files are never executed."""

from config_invariants_common import MISSING
from config_invariants_php_scan import PhpConfigError, parse_config

CONFIGS = (("phpinsights.php", 94), ("phpinsights-tests.php", 95))
KEYS = ("min-quality", "min-complexity", "min-architecture", "min-style")
STATIC_MESSAGE = (
    "must be a static array (`return [...];` of plain strings, integers, "
    "true/false/null, ::class names and nested arrays; no variables, calls, "
    "operators, ternaries, interpolated or escaped strings, constants or "
    "duplicate keys)"
)


def _requirements(config, errors, name):
    """The requirements mapping, or None after reporting why it is unusable."""
    if "requirements" not in config:
        errors.append(f"{name}: requirements must be defined exactly once")
        return None
    requirements = config["requirements"]
    valid = isinstance(requirements, dict) and all(
        key in KEYS and type(value) is int for key, value in requirements.items()
    )
    if not valid:
        errors.append(
            f"{name}: requirements may only hold literal "
            "'min-quality', 'min-complexity', 'min-architecture' and "
            "'min-style' integer entries"
        )
        return None
    return requirements


def _check_minimums(requirements, complexity, errors, name):
    for key in KEYS:
        minimum = complexity if key == "min-complexity" else 100
        if key not in requirements:
            errors.append(f"{name}: {key} must be defined exactly once")
        elif requirements[key] < minimum:
            errors.append(
                f"{name}: {key} must not be lowered "
                f"(minimum {minimum}, found {requirements[key]})"
            )


def check_phpinsights_file(root, name, complexity, errors):
    """One phpinsights config: literal requirements at or above the minimums."""
    path = root / name
    if not path.is_file():
        errors.append(f"{name}: {MISSING} (phpinsights thresholds)")
        return
    try:
        config = parse_config(path.read_text(encoding="utf-8"))
    except PhpConfigError as error:
        errors.append(f"{name}: {STATIC_MESSAGE}: {error}")
        return
    requirements = _requirements(config, errors, name)
    if requirements is not None:
        _check_minimums(requirements, complexity, errors, name)


def check_phpinsights(root, errors):
    """phpinsights thresholds: complexity 94/95, everything else 100."""
    for name, complexity in CONFIGS:
        check_phpinsights_file(root, name, complexity, errors)
