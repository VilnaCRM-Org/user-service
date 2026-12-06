"""Production-default invariants for the compose files."""

from config_invariants_common import (
    CORS_ENV,
    CORS_FAIL_CLOSED,
    DEBUG_MESSAGE,
    as_text,
    is_truthy,
    load_strict_yaml,
)

CORS_PASS_THROUGH = (
    CORS_FAIL_CLOSED,
    "${" + CORS_ENV + "}",
    "${" + CORS_ENV + ":-" + CORS_FAIL_CLOSED + "}",
)
BASE_COMPOSE = "docker-compose.yml"
PROD_SERVICES = ("php", "app-prod")
PROD_TARGET = "frankenphp_prod"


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


def _services(document):
    services = document.get("services") if isinstance(document, dict) else None
    return services if isinstance(services, dict) else {}


def _check_service_environment(name, service_name, environment, prod, errors):
    if prod and environment.get("APP_ENV", "prod") != "prod":
        errors.append(f"{name}: service {service_name} must run with APP_ENV=prod")
    if is_truthy(environment.get("APP_DEBUG", "")):
        errors.append(f"{name}: {DEBUG_MESSAGE}")
    origin = environment.get(CORS_ENV)
    if origin is not None and origin not in CORS_PASS_THROUGH:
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
