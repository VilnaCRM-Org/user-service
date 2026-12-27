#!/usr/bin/env python3
"""Lint the GO Feature Flag files of the service (deploy/flags/*.yaml).

Rules, each violation printed as `file: reason`:
  1. Every flag has a `false` variation and a default rule that serves it: the flag is off by default.
  2. `user-service.k8s-exposure` exists, and its `metadata.exposureLadder` is [qa, 1, 5, 25, 50, 100].
  3. A rollout step above 5 % (a percentage rule of the default rule, a targeting rule or a scheduled
     step) needs a signed availability record: deploy/flags/availability-record.yaml with `signed: true`,
     `signed_by` and `signed_at`. The location and format of the record are assumption A5 of the
     user-service Kubernetes plan; the platform may move them.
  4. Every flag key that the Rust sources read (`Flag::off("key")`) is defined in every deploy file, so a flag
     is removed from no environment while the code still references it. Keys of the local relay file
     (scripts/compose/goff/flags.yaml) are exempt.
  5. A flag name starts with `user-service.`: the relay merges the files of all services, and the last one wins.

Usage: flags-lint.py [--root DIR] [file ...]
  --root DIR  the repository root (default: the current directory)
  file ...    flag files to lint (default: deploy/flags/test.yaml and deploy/flags/prod.yaml)
Exit status: 0 clean, 1 violations, 2 usage error.
"""
import pathlib
import re
import sys

import yaml

EXPOSURE_FLAG = "user-service.k8s-exposure"
PREFIX = "user-service."
LADDER = ["qa", 1, 5, 25, 50, 100]
MAX_UNSIGNED_PERCENT = 5
RECORD = "deploy/flags/availability-record.yaml"
TARGETS = ("recovery_time", "data_loss")  # a signature under an empty target promises nothing
DEFAULT_FILES = ["deploy/flags/test.yaml", "deploy/flags/prod.yaml"]
LOCAL_FILE = "scripts/compose/goff/flags.yaml"
FLAG_IN_CODE = re.compile(r'Flag::off\(\s*"([^"]+)"\s*\)')


def load(path):
    with open(path, encoding="utf-8") as handle:
        return yaml.safe_load(handle)


def serves_off(rule, variations):
    """Whether a rule serves the variation whose value is false and nothing else."""
    if not isinstance(rule, dict):
        return False
    if "variation" in rule:
        return variations.get(rule["variation"]) is False
    percentage = rule.get("percentage")
    if isinstance(percentage, dict) and percentage:
        return all(variations.get(name) is False or share == 0 for name, share in percentage.items())
    return False


def on_percent(rule, variations):
    """The share, in percent, that a rule serves a variation whose value is true."""
    if not isinstance(rule, dict):
        return 0
    if "variation" in rule:
        return 100 if variations.get(rule["variation"]) is True else 0
    percentage = rule.get("percentage")
    if isinstance(percentage, dict):
        total = sum(percentage.values()) or 1
        on = sum(share for name, share in percentage.items() if variations.get(name) is True)
        return on * 100 / total
    return 0


def rollout_rules(flag):
    """Yields every rule of a flag that can serve true to a share of callers, except the cohort rules."""
    yield flag.get("defaultRule")
    for step in flag.get("scheduledRollout") or []:
        yield step.get("defaultRule")
        for rule in step.get("targeting") or []:
            yield rule
    for rule in flag.get("targeting") or []:
        if "percentage" in rule:
            yield rule


def is_signed(root):
    path = root / RECORD
    if not path.is_file():
        return False
    record = load(path)
    return (
        isinstance(record, dict)
        and record.get("signed") is True
        and bool(record.get("signed_by"))
        and bool(record.get("signed_at"))
        and all(record[target] for target in TARGETS if target in record)
    )


def lint_flag(name, flag, signed):
    problems = []
    variations = flag.get("variations") if isinstance(flag, dict) else None
    if not isinstance(variations, dict) or False not in variations.values():
        return [f"{name}: has no `false` variation"]
    if not serves_off(flag.get("defaultRule"), variations):
        problems.append(f"{name}: the default rule does not serve the off variation")
    if not signed:
        for rule in rollout_rules(flag):
            if on_percent(rule, variations) > MAX_UNSIGNED_PERCENT and rule is not flag.get("defaultRule"):
                problems.append(f"{name}: a step above {MAX_UNSIGNED_PERCENT} % needs a signed availability record ({RECORD})")
                break
        if on_percent(flag.get("defaultRule"), variations) > MAX_UNSIGNED_PERCENT:
            problems.append(f"{name}: the default rule serves above {MAX_UNSIGNED_PERCENT} % without a signed availability record ({RECORD})")
    return problems


def lint_file(path, signed):
    try:
        flags = load(path)
    except (OSError, yaml.YAMLError) as error:
        return [f"{path}: cannot be read: {error}"]
    if not isinstance(flags, dict) or not flags:
        return [f"{path}: holds no flags"]
    problems = []
    for name, flag in flags.items():
        if not str(name).startswith(PREFIX):
            problems.append(f"{path}: {name}: the name of a flag of this service starts with `{PREFIX}`")
        problems += [f"{path}: {p}" for p in lint_flag(name, flag, signed)]
    exposure = flags.get(EXPOSURE_FLAG)
    if exposure is None:
        problems.append(f"{path}: {EXPOSURE_FLAG} is not defined")
    elif (exposure.get("metadata") or {}).get("exposureLadder") != LADDER:
        problems.append(f"{path}: {EXPOSURE_FLAG} must declare metadata.exposureLadder {LADDER}")
    return problems


def referenced_keys(root):
    keys = {}
    for source in sorted((root / "crates").rglob("*.rs")) if (root / "crates").is_dir() else []:
        if source.name == "tests.rs" or "tests" in source.parts:
            continue
        for key in FLAG_IN_CODE.findall(source.read_text(encoding="utf-8")):
            keys.setdefault(key, source)
    return keys


def lint_references(files, root):
    defined = {}
    for path in files:
        try:
            loaded = load(path)
        except (OSError, yaml.YAMLError):
            loaded = None
        defined[path] = set(loaded) if isinstance(loaded, dict) else set()
    local = root / LOCAL_FILE
    local_keys = set(load(local) or {}) if local.is_file() else set()
    problems = []
    for key, source in referenced_keys(root).items():
        lacking = [path for path, keys in defined.items() if key not in keys]
        if key in local_keys or not lacking:
            continue
        if len(lacking) == len(defined):
            problems.append(f"{source}: flag {key} is read by the code but defined in no deploy flag file")
        else:
            problems += [f"{source}: flag {key} is read by the code but not defined in {path}" for path in lacking]
    return problems


def main(argv):
    root = pathlib.Path(".")
    arguments = list(argv)
    if arguments[:1] == ["--root"]:
        if len(arguments) < 2:
            print("usage: flags-lint.py [--root DIR] [file ...]", file=sys.stderr)
            return 2
        root = pathlib.Path(arguments[1])
        arguments = arguments[2:]
    paths = [pathlib.Path(a) for a in arguments] or [root / f for f in DEFAULT_FILES]
    missing = [p for p in paths if not p.is_file()]
    if missing:
        print(f"flags-lint: no such file: {missing[0]}", file=sys.stderr)
        return 2
    signed = is_signed(root)
    problems = []
    for path in paths:
        problems += lint_file(path, signed)
    problems += lint_references(paths, root)
    for problem in problems:
        print(problem)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
