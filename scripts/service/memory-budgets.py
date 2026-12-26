#!/usr/bin/env python3
"""Print the memory budget of each process of the soak run, as `name=KiB` pairs (tests/Load/run-soak.sh).

Usage: scripts/service/memory-budgets.py [values-file...]        (default: values-test.yaml and values-prod.yaml)
A budget is 80 % of the smallest memory limit that the container has in one of the environments, because one soak speaks
for both; the name is the compose service that runs the same command. Exit status: 0 the budgets are printed; 1 a limit is missing or has no unit of Mi or Gi.
"""
import re
import sys
from pathlib import Path

import yaml

SHARE = 0.8
CHART = Path(__file__).resolve().parents[2] / "deploy/chart"
VALUES = (CHART / "values-test.yaml", CHART / "values-prod.yaml")
LIMITS = {
    "app": ("resources",),
    "outbox-relay": ("workers", "outbox", "resources"),
    "mail-relay": ("workers", "outbox", "mailResources"),
    "consumer": ("workers", "events", "resources"),
}


def kibibytes(quantity: str) -> int:
    match = re.fullmatch(r"([0-9]+)(Mi|Gi)", str(quantity))
    if match is None:
        raise ValueError(f"{quantity!r} is not a memory limit in Mi or Gi")
    return int(match[1]) * {"Mi": 1024, "Gi": 1024 * 1024}[match[2]]


def budgets(values: dict) -> dict[str, int]:
    found = {}
    for name, path in LIMITS.items():
        node = values
        for key in path:
            node = node[key]
        found[name] = int(kibibytes(node["limits"]["memory"]) * SHARE)
    return found


def smallest(every: list[dict[str, int]]) -> dict[str, int]:
    return {name: min(found[name] for found in every) for name in LIMITS}


def main() -> int:
    every = []
    for path in [Path(argument) for argument in sys.argv[1:]] or VALUES:
        try:
            every.append(budgets(yaml.safe_load(path.read_text(encoding="utf-8"))))
        except (KeyError, TypeError, ValueError, OSError) as error:
            print(f"memory-budgets: {path}: {type(error).__name__}: {error}", file=sys.stderr)
            return 1
    found = smallest(every)
    print(" ".join(f"{name}={kib}" for name, kib in found.items()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
