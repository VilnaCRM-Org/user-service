#!/usr/bin/env python3
"""Print the memory budget of each process of the soak run, as `name=KiB` pairs (tests/Load/run-soak.sh).

Usage: scripts/service/memory-budgets.py [values-file]        (default deploy/helm/user-service/values-prod.yaml)
A budget is 80 % of the memory limit of the container in production; the name is the compose service that runs the same
command. Exit status: 0 the budgets are printed; 1 a limit is missing or has no unit of Mi or Gi.
"""
import re
import sys
from pathlib import Path

import yaml

SHARE = 0.8
VALUES = Path(__file__).resolve().parents[2] / "deploy/helm/user-service/values-prod.yaml"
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


def main() -> int:
    path = Path(sys.argv[1]) if len(sys.argv) > 1 else VALUES
    try:
        found = budgets(yaml.safe_load(path.read_text(encoding="utf-8")))
    except (KeyError, TypeError, ValueError, OSError) as error:
        print(f"memory-budgets: {path}: {type(error).__name__}: {error}", file=sys.stderr)
        return 1
    print(" ".join(f"{name}={kib}" for name, kib in found.items()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
