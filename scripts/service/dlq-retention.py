#!/usr/bin/env python3
"""Fail when a dead-letter topic keeps its messages for less than 14 days (NFR-20).

Usage: dlq-retention.py [--root DIR]   (default: the current directory)
Exit status: 0 every dead-letter topic keeps 14 days or more, 1 a violation (one line each), 2 usage error.

What is read:
- `deploy/kafka/topics.yaml`, the one list of topics (also read by `scripts/compose/kafka-init.sh`), with the
  line format that script reads: a `- name: <topic>` line followed by `<key>: <value>` lines. A topic is a
  dead-letter topic when its name has a word `dlq`, `deadletter`, `dead-letter` or `dead_letter` (words are
  separated by `.`, `_` or `-`). It needs a `retention.ms` of at least 14 days; -1 keeps messages for ever, a
  missing value leaves the broker default of 7 days, and a text is no value. A file without any dead-letter
  topic fails as well, so that renaming the topic cannot switch the check off.
- `scripts/compose/kafka-init.sh`: a `retention.ms` that the script itself sets to a number below 14 days would
  override the file for the topics it creates, so it fails too.
"""
import argparse
import pathlib
import re
import sys

MINIMUM_MS = 14 * 24 * 60 * 60 * 1000
DEAD_LETTER = re.compile(r"(?:^|[._-])(?:dlq|deadletter|dead-letter|dead_letter|dead\.letter)(?:$|[._-])", re.I)
NAME = re.compile(r"^\s*-\s*name:\s*(\S+)")
PAIR = re.compile(r"^\s+([A-Za-z][A-Za-z0-9._-]*):\s*(\S+)")
SCRIPT_SETTING = re.compile(r"retention\.ms\s*[=:]\s*['\"]?(\S+?)['\"]?(?:\s|$)")


def topics(text):
    """The topics of the file as (name, settings) pairs, in the order of the file."""
    found = []
    for line in text.splitlines():
        line = re.sub(r"\s*#.*", "", line)
        named = NAME.match(line)
        if named:
            found.append((named.group(1), {}))
            continue
        pair = PAIR.match(line)
        if pair and found:
            found[-1][1][pair.group(1)] = pair.group(2)
    return found


def short(value):
    """A retention, as the days it is, for a message."""
    return f"{value / 86_400_000:g} days"


def check_topics(path, text):
    violations = []
    for name, settings in topics(text):
        if not DEAD_LETTER.search(name):
            continue
        value = settings.get("retention.ms")
        if value is None:
            violations.append(f"{path}: the dead-letter topic {name} has no retention.ms (the broker default is 7 days)")
        elif not re.fullmatch(r"-?\d+", value):
            violations.append(f"{path}: the dead-letter topic {name} has retention.ms {value}, which is not a number")
        elif int(value) != -1 and int(value) < MINIMUM_MS:
            violations.append(
                f"{path}: the dead-letter topic {name} keeps its messages {short(int(value))}, less than 14 days"
            )
    return violations


def check_script(path, text):
    violations = []
    for number, line in enumerate(text.splitlines(), 1):
        setting = SCRIPT_SETTING.search(line)
        if setting and re.fullmatch(r"\d+", setting.group(1)) and int(setting.group(1)) < MINIMUM_MS:
            violations.append(f"{path}:{number}: retention.ms {setting.group(1)} is less than 14 days")
    return violations


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", default=".", help="the tree to check")
    arguments = parser.parse_args(argv)
    root = pathlib.Path(arguments.root)
    topics_file = root / "deploy/kafka/topics.yaml"
    if not topics_file.is_file():
        print(f"dlq-retention: cannot read {topics_file}", file=sys.stderr)
        return 2
    violations = check_topics("deploy/kafka/topics.yaml", topics_file.read_text())
    if not any(DEAD_LETTER.search(name) for name, _ in topics(topics_file.read_text())):
        violations.append("deploy/kafka/topics.yaml: no dead-letter topic is declared")
    script = root / "scripts/compose/kafka-init.sh"
    if script.is_file():
        violations += check_script("scripts/compose/kafka-init.sh", script.read_text())
    for violation in violations:
        print(violation)
    if violations:
        print("dlq-retention: a dead-letter topic must keep its messages 14 days or more (NFR-20)", file=sys.stderr)
        return 1
    print("dlq-retention: every dead-letter topic keeps its messages 14 days or more")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
