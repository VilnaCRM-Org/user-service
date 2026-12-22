#!/usr/bin/env python3
"""The routing labels of the alerts, part of `make observability-lint`.

Usage: alert-routing.py <rules.yaml>...

The platform routes a runtime alert to Slack and to a GitHub issue by its `severity` label (`critical` pages,
`warning` is a ticket). An alert without one of these values matches no route and would be lost, so every alert of the
rendered rules has to carry one. Exit status: 0 every alert is routable; 1 one is not; 2 usage error or no alert.
"""
import pathlib
import sys

import yaml

ROUTED = frozenset({"critical", "warning"})


def unrouted(rules):
    """(number of alerts, the alerts that no route matches) of one rule file."""
    alerts = [rule for group in rules.get("groups", []) for rule in group.get("rules", []) if "alert" in rule]
    lost = []
    for rule in alerts:
        severity = (rule.get("labels") or {}).get("severity")
        if severity not in ROUTED:
            lost.append(f"{rule['alert']}: no route matches severity {severity!r}")
    return len(alerts), lost


def main(paths):
    if not paths:
        print("usage: alert-routing.py <rules.yaml>...", file=sys.stderr)
        return 2
    total, lost = 0, []
    for path in paths:
        count, missing = unrouted(yaml.safe_load(pathlib.Path(path).read_text()) or {})
        total, lost = total + count, lost + missing
    for line in lost:
        print(f"alert-routing: {line}", file=sys.stderr)
    if total == 0:
        print("alert-routing: the rules hold no alert", file=sys.stderr)
        return 2
    print(f"alert-routing: {total - len(lost)} of {total} alerts are routed")
    return 1 if lost else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
