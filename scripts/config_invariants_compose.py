"""Production-default invariants for the compose files."""

import re

from config_invariants_common import (
    CORS_ENV,
    CORS_FAIL_CLOSED,
    DEBUG_MESSAGE,
    as_text,
    is_disabled,
    load_strict_yaml,
    unquote,
)

CORS_PASS_THROUGH = (
    CORS_FAIL_CLOSED,
    "${" + CORS_ENV + "}",
    "${" + CORS_ENV + ":-" + CORS_FAIL_CLOSED + "}",
)
BASE_COMPOSE = "docker-compose.yml"
PROD_SERVICES = ("php", "app-prod")
PROD_TARGET = "frankenphp_prod"
DEBUG_INTERPOLATION = re.compile(r"\$\{[A-Za-z_][A-Za-z0-9_]*:?-([^${}]*)\}")


def service_environment(service):
    """Normalises a compose environment (mapping or list) to a dict."""
    environment = service.get("environment") if isinstance(service, dict) else None
    if isinstance(environment, dict):
        return {
            str(key): None if value is None else as_text(value)
            for key, value in environment.items()
        }
    result = {}
    for item in environment or []:
        key, separator, value = str(item).partition("=")
        result[key] = value if separator else None
    return result


def _inherits_from_host(value, key):
    """A bare entry or a default-less ${KEY} takes the value from the host."""
    if value is None:
        return True
    pattern = r"\$(\{" + re.escape(key) + r"\}|" + re.escape(key) + r")"
    return re.fullmatch(pattern, value.strip().strip("'\"")) is not None


def _services(document):
    services = document.get("services") if isinstance(document, dict) else None
    return services if isinstance(services, dict) else {}


def _debug_default(value):
    """The default of a full-value ${NAME:-default}; None for any other `$` use."""
    match = DEBUG_INTERPOLATION.fullmatch(unquote(value))
    return match.group(1) if match else None


def _check_debug(name, service_name, environment, errors):
    if "APP_DEBUG" not in environment:
        return
    value = environment["APP_DEBUG"]
    inherited = (
        f"{name}: service {service_name} must not inherit APP_DEBUG from the host"
    )
    if value is None:
        errors.append(inherited)
        return
    effective = value
    if "$" in value:
        effective = _debug_default(value)
        if effective is None:
            errors.append(inherited)
            return
    if not is_disabled(effective):
        errors.append(f"{name}: {DEBUG_MESSAGE}")


def _check_service_environment(name, service_name, environment, prod, errors):
    if prod and environment.get("APP_ENV", "prod") != "prod":
        errors.append(f"{name}: service {service_name} must run with APP_ENV=prod")
    _check_debug(name, service_name, environment, errors)
    origin = environment.get(CORS_ENV, "(?!)")
    if not _inherits_from_host(origin, CORS_ENV) and origin not in CORS_PASS_THROUGH:
        errors.append(
            f"{name}: service {service_name} must keep {CORS_ENV} "
            "fail-closed or a pass-through"
        )


def _check_build_targets(name, services, errors):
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


def _check_app_prod_env(name, services, errors):
    app_prod = service_environment(services.get("app-prod"))
    if app_prod.get("APP_ENV") != "prod":
        errors.append(f"{name}: the app-prod service must run with APP_ENV=prod")


def check_compose(root, name, errors):
    """docker-compose files: production services stay in prod mode."""
    base_file = name == BASE_COMPOSE
    document = load_strict_yaml(root, name, errors, required=base_file)
    if document is None:
        return
    services = _services(document)
    for service_name, service in services.items():
        prod = not base_file or service_name in PROD_SERVICES
        environment = service_environment(service)
        _check_service_environment(name, service_name, environment, prod, errors)
    if base_file:
        _check_build_targets(name, services, errors)
        _check_app_prod_env(name, services, errors)
