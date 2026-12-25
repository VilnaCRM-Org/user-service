#!/usr/bin/env python3
"""Fail when a prepared file of deploy/platform-activation no longer fits the repository.

Usage: platform-activation.py [--root DIR]   (default: the repository of this script)

The files wait for a change of the platform, so nothing else would notice that they became stale:
- kafka-values.yaml declares exactly the topics of deploy/kafka/topics.yaml, with their partitions and settings; it may
  add settings that the local broker does not need;
- every *.patch still applies. Delete a patch in the pull request that applies it.

Exit status: 0 everything fits, 1 a difference (one line each), 2 a file that cannot be read.
"""
import argparse
import pathlib
import subprocess
import sys

import yaml

ROOT = pathlib.Path(__file__).resolve().parents[2]
FOLDER = "deploy/platform-activation"


def loaded(path):
    return yaml.safe_load(path.read_text(encoding="utf-8"))


def declared(topic):
    """A topic of the platform values in the form of topics.yaml, all settings as texts."""
    return {"partitions": str(topic["partitions"]), **{key: str(value) for key, value in topic["config"].items()}}


def topic_problems(wanted, given):
    problems = []
    for name in sorted(set(wanted) | set(given)):
        if name not in given or name not in wanted:
            problems.append(f"the topic {name} is only in {'topics.yaml' if name in wanted else 'kafka-values.yaml'}")
            continue
        for key, value in wanted[name].items():
            if given[name].get(key) != value:
                problems.append(f"{key} of {name} is {given[name].get(key)}, topics.yaml has {value}")
    return problems


def kafka_problems(root):
    path = root / FOLDER / "kafka-values.yaml"
    if not path.is_file():
        return []
    listed = loaded(root / "deploy/kafka/topics.yaml")["topics"]
    wanted = {row["name"]: {key: str(value) for key, value in row.items() if key != "name"} for row in listed}
    given = {row["name"]: declared(row) for row in loaded(path)["vilna-service"]["kafka"]["topics"]}
    return [f"{FOLDER}/kafka-values.yaml: {problem}" for problem in topic_problems(wanted, given)]


def patch_problems(root):
    problems = []
    for patch in sorted((root / FOLDER).glob("*.patch")):
        result = subprocess.run(
            ["git", "apply", "--check", str(patch)], cwd=root, capture_output=True, text=True, check=False
        )
        if result.returncode:
            problems.append(f"{FOLDER}/{patch.name} does not apply: {result.stderr.strip().splitlines()[0]}")
    return problems


def main(argv):
    parser = argparse.ArgumentParser(description="Check the files that wait for the platform.")
    parser.add_argument("--root", type=pathlib.Path, default=ROOT)
    root = parser.parse_args(argv).root
    try:
        problems = kafka_problems(root) + patch_problems(root)
    except (OSError, KeyError, TypeError, yaml.YAMLError) as error:
        print(f"platform-activation: {type(error).__name__}: {error}", file=sys.stderr)
        return 2
    for problem in problems:
        print(problem, file=sys.stderr)
    if not problems:
        print("platform-activation: the prepared files fit")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
