"""Effective APP_ENV and APP_DEBUG of a Dockerfile stage, resolved statically."""

import re

from config_invariants_common import DEBUG_MESSAGE, is_disabled

GUARDED = ("APP_ENV", "APP_DEBUG")
UNRESOLVED = None
# Stands for a `$` that Docker keeps literally (inside single quotes or escaped
# as `\$`), so it is never resolved as a reference.
LITERAL_DOLLAR = "\x00"
# The lexer marks each `$NAME` or `${NAME}` reference where Docker reads it, so
# quotes that end a name (`$A"B"`) are respected; any other `$` form becomes
# UNRESOLVABLE, which fails closed for APP_ENV and APP_DEBUG.
REFERENCE = re.compile("\x01([^\x00-\x03]+)\x02")
UNRESOLVABLE = "\x03"
# The marker characters; the lexer turns any of them found in the Dockerfile
# into UNRESOLVABLE, so file content can never imitate a marker.
RESERVED = frozenset("\x00\x01\x02\x03")


def reference_marker(name):
    """The marker the lexer writes for a `$NAME` or `${NAME}` reference."""
    return f"\x01{name}\x02"


def stage_chain(stages, stage):
    """The stage and its ancestors that are stages, root first."""
    chain = []
    while stage in stages and stage not in chain:
        chain.append(stage)
        stage = stages[stage]["parent"]
    return list(reversed(chain))


def resolve(value, env):
    """Substitutes marked references from earlier ENV values; None if impossible."""
    if UNRESOLVABLE in value:
        return UNRESOLVED

    def lookup(match):
        found = env.get(match.group(1), UNRESOLVED)
        if found is UNRESOLVED:
            raise KeyError(match.group(1))
        return found

    try:
        text = REFERENCE.sub(lookup, value)
    except KeyError:
        return UNRESOLVED
    return text


def _apply_env(pairs, env, problems):
    snapshot = dict(env)
    for key, value in pairs:
        resolved = resolve(value, snapshot)
        if resolved is UNRESOLVED and key in GUARDED:
            problems.append(
                f"{key} must be a literal or resolve to one from earlier ENV"
            )
        env[key] = resolved


def effective_env(stages, stage):
    """Returns (env, problems) after applying the chain's ARG and ENV in order."""
    env, problems = {}, []
    for name in stage_chain(stages, stage):
        for kind, payload in stages[name]["ops"]:
            if kind == "ARG" and payload in GUARDED:
                problems.append(f"ARG {payload} is forbidden (stage {name})")
            elif kind == "ENV":
                _apply_env(payload, env, problems)
    return env, problems


def check_effective(stages, stage, errors):
    """Reports ARG, unresolvable, wrong APP_ENV and enabled APP_DEBUG problems."""
    env, problems = effective_env(stages, stage)
    messages = [f"Dockerfile: {problem} ({stage})" for problem in problems]
    if "APP_ENV" not in env:
        messages.append(f"Dockerfile: stage {stage} must set APP_ENV=prod (not set)")
    app_env = env.get("APP_ENV", "prod")
    if app_env != "prod" and app_env is not UNRESOLVED:
        shown = app_env.replace(LITERAL_DOLLAR, "$")
        messages.append(
            f"Dockerfile: stage {stage} must run with APP_ENV=prod (effective {shown})"
        )
    debug = env.get("APP_DEBUG", "0")
    if debug is not UNRESOLVED and not is_disabled(debug):
        messages.append(f"Dockerfile: {DEBUG_MESSAGE} ({stage})")
    for message in messages:
        if message not in errors:
            errors.append(message)
