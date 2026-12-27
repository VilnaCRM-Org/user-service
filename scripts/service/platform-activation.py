#!/usr/bin/env python3
"""Fail when the Kafka declaration of the chart does not name the topics of the local broker.

Usage: platform-activation.py [--root DIR]   (default: the repository of this script)

The declaration waits for the Kafka of the platform, so nothing else would notice that it became stale: vilna-service.kafka
of deploy/chart/values.yaml has exactly the topics of deploy/kafka/topics.yaml, with their partitions and settings; it may
add settings that the local broker does not need. The values of an environment may only switch it on and hold the sealed
password: Helm replaces a list as a whole, so topics or rights there would replace the declaration. That every *.patch of deploy/platform-activation still applies is
checked by prepared-patches.sh.

Exit status: 0 everything fits, 1 a difference (one line each), 2 a file that cannot be read.
"""
import argparse
import pathlib
import sys

import yaml

ROOT = pathlib.Path(__file__).resolve().parents[2]
VALUES = "deploy/chart/values.yaml"
ENVIRONMENTS = ("deploy/chart/values-test.yaml", "deploy/chart/values-prod.yaml")
ENVIRONMENT_KEYS = {"enabled", "sealedUsers"}


def loaded(path):
    return yaml.safe_load(path.read_text(encoding="utf-8"))


def declared(topic):
    """A topic of the platform values in the form of topics.yaml, all settings as texts."""
    return {"partitions": str(topic["partitions"]), **{key: str(value) for key, value in topic["config"].items()}}


def topic_problems(wanted, given):
    problems = []
    for name in sorted(set(wanted) | set(given)):
        if name not in given or name not in wanted:
            problems.append(f"the topic {name} is only in {'topics.yaml' if name in wanted else 'values.yaml'}")
            continue
        for key, value in wanted[name].items():
            if given[name].get(key) != value:
                problems.append(f"{key} of {name} is {given[name].get(key)}, topics.yaml has {value}")
    return problems


def environment_problems(root):
    problems = []
    for name in ENVIRONMENTS:
        kafka = (loaded(root / name).get("vilna-service") or {}).get("kafka") or {}
        problems += [f"{name}: vilna-service.kafka.{key} belongs in {VALUES}" for key in sorted(set(kafka) - ENVIRONMENT_KEYS)]
    return problems


def kafka_problems(root):
    listed = loaded(root / "deploy/kafka/topics.yaml")["topics"]
    wanted = {row["name"]: {key: str(value) for key, value in row.items() if key != "name"} for row in listed}
    given = {row["name"]: declared(row) for row in loaded(root / VALUES)["vilna-service"]["kafka"]["topics"]}
    return [f"{VALUES}: {problem}" for problem in topic_problems(wanted, given)]


def main(argv):
    parser = argparse.ArgumentParser(description="Compare the Kafka declaration with the local topics.")
    parser.add_argument("--root", type=pathlib.Path, default=ROOT)
    root = parser.parse_args(argv).root
    try:
        problems = kafka_problems(root) + environment_problems(root)
    except (OSError, AttributeError, KeyError, TypeError, yaml.YAMLError) as error:
        print(f"platform-activation: {type(error).__name__}: {error}", file=sys.stderr)
        return 2
    for problem in problems:
        print(problem, file=sys.stderr)
    if not problems:
        print("platform-activation: the Kafka declaration fits")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
