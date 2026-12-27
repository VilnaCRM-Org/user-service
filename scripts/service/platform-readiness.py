#!/usr/bin/env python3
"""Refuse to publish while the values of an environment still hold a placeholder.

Usage: scripts/service/platform-readiness.py --env test|prod [--values FILE]
Every sealed credential must be a real blob of `kubeseal`, and no setting may hold a `<placeholder>`. The zero digest of
the image is no finding: the release record replaces it (docs/platform.md). It prints the names of the values, never a
value. Exit status: 0 the values are complete; 1 a placeholder is left; 2 usage error.
"""
import argparse
import re
import sys
from pathlib import Path

import yaml

CHART = Path(__file__).resolve().parents[2] / "deploy/chart"
# The sealed credentials of the chart and the sealed Kafka password of the library chart.
SEALED_KEYS = {"encryptedData", "sealedUsers"}
PLACEHOLDER_BLOB = re.compile(r"placeholder", re.IGNORECASE)
PLACEHOLDER_SETTING = re.compile(r"<[a-z][a-z0-9-]*>")
# A blob of kubeseal is base64 and holds at least a 4096-bit wrapped key.
BLOB = re.compile(r"Ag[A-Za-z0-9+/]{598,}={0,2}")


def leaves(node, path=()):
    if isinstance(node, dict):
        for key, value in node.items():
            yield from leaves(value, (*path, str(key)))
    elif isinstance(node, list):
        for index, value in enumerate(node):
            yield from leaves(value, (*path, str(index)))
    else:
        yield path, node


def findings(values):
    found = []
    for path, value in leaves(values):
        name = ".".join(path)
        text = "" if value is None else str(value)
        if SEALED_KEYS.intersection(path):
            if PLACEHOLDER_BLOB.search(text):
                found.append(f"{name} is a placeholder: seal the value")
            elif not BLOB.fullmatch(text):
                found.append(f"{name} is no output of kubeseal --raw")
        elif PLACEHOLDER_SETTING.search(text):
            found.append(f"{name} holds a placeholder")
    if not any("encryptedData" in path for path, _ in leaves(values)):
        found.append("sealedSecrets holds no encrypted data")
    return found


def main():
    parser = argparse.ArgumentParser(description="Refuse to publish while a placeholder is left.")
    parser.add_argument("--env", choices=("test", "prod"), required=True)
    parser.add_argument("--values", type=Path)
    options = parser.parse_args()
    path = options.values or CHART / f"values-{options.env}.yaml"
    try:
        values = yaml.safe_load(path.read_text(encoding="utf-8"))
    except (OSError, yaml.YAMLError):
        print(f"platform-readiness: cannot read {path}", file=sys.stderr)
        return 2
    found = findings(values)
    for line in found:
        print(f"platform-readiness: {options.env}: {line}", file=sys.stderr)
    if found:
        return 1
    print(f"platform-readiness: the values of {options.env} are complete")
    return 0


if __name__ == "__main__":
    sys.exit(main())
