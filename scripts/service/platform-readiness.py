#!/usr/bin/env python3
"""Refuse to publish while the values of an environment still hold a placeholder.

Usage: scripts/service/platform-readiness.py --env test|prod [--values FILE]
The values are those of the chart with the file of the environment on top. Every sealed credential must be a real blob of
`kubeseal`, no setting may hold a `<placeholder>`, the sender of the mails must be set, and the relay needs the user name
and the password or neither, as the avatar bucket needs both parts of its token or neither. The zero digest of the image is no finding: the release record replaces it
(docs/platform.md). It prints the names of the values, never a value. Exit status: 0 the
values are complete; 1 a finding; 2 usage error.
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


def merged(base, over):
    """The values as Helm merges them: maps key by key, anything else is replaced."""
    if isinstance(base, dict) and isinstance(over, dict):
        return {**base, **{key: merged(base.get(key), value) for key, value in over.items()}}
    return over


def sealed_secret(values):
    return ((values.get("sealedSecrets") or {}).get("secret") or {}).get("encryptedData") or {}


def avatar_findings(values):
    """The object store serves the avatars itself, so the API must know its public address."""
    config, sealed = values.get("config") or {}, sealed_secret(values)
    # With one half the service does not start; without both it starts and refuses the uploads.
    if bool(sealed.get("AVATAR_S3_ACCESS_KEY_ID")) != bool(sealed.get("AVATAR_S3_SECRET_ACCESS_KEY")):
        yield "the sealed AVATAR_S3_ACCESS_KEY_ID and AVATAR_S3_SECRET_ACCESS_KEY must be set together"
    address = str(config.get("AVATAR_PUBLIC_BASE_URL") or "")
    if config.get("AVATAR_STORAGE_DRIVER") == "s3" and not address.startswith("https://"):
        yield "config.AVATAR_PUBLIC_BASE_URL is no https:// address (the default is an example address)"


def mail_findings(values):
    """The service starts without these settings and then sends no mail that arrives."""
    config, sealed = values.get("config") or {}, sealed_secret(values)
    if not config.get("MAIL_SENDER"):
        yield "config.MAIL_SENDER is not set: the default is an example address"
    # The chart renders a number as a text, so 0 is a user name too.
    if (config.get("SMTP_USERNAME") not in (None, "")) != bool(sealed.get("SMTP_PASSWORD")):
        yield "config.SMTP_USERNAME and the sealed SMTP_PASSWORD must be set together"


def findings(values):
    found = []
    for path, value in leaves(values):
        name = ".".join(path)
        text = "" if value is None else str(value)
        if value is None and path[-1] in SEALED_KEYS:
            continue  # an empty map of values.yaml: nothing is sealed there
        if SEALED_KEYS.intersection(path):
            if PLACEHOLDER_BLOB.search(text):
                found.append(f"{name} is a placeholder: seal the value")
            elif not BLOB.fullmatch(text):
                found.append(f"{name} is no output of kubeseal --raw")
        elif PLACEHOLDER_SETTING.search(text):
            found.append(f"{name} holds a placeholder")
    if not any("encryptedData" in path[:-1] for path, _ in leaves(values)):
        found.append("sealedSecrets holds no encrypted data")
    if (values.get("sealedSecrets") or {}).get("enabled") is not True:
        found.append("sealedSecrets.enabled is not true: the chart would create no Secret")
    return [*found, *mail_findings(values), *avatar_findings(values)]


def main():
    parser = argparse.ArgumentParser(description="Refuse to publish while a placeholder is left.")
    parser.add_argument("--env", choices=("test", "prod"), required=True)
    parser.add_argument("--values", type=Path)
    options = parser.parse_args()
    path = options.values or CHART / f"values-{options.env}.yaml"
    try:
        files = (CHART / "values.yaml", path)
        values = merged(*(yaml.safe_load(file.read_text(encoding="utf-8")) or {} for file in files))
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
