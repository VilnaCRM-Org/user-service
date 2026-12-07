"""File helpers shared by the supply-chain gate (#452) scanners."""

import os
import re

SKIP_DIRS = {".git", "node_modules", "vendor", "var"}


def finding(root, path, number, message):
    print(f"::error file={os.path.relpath(path, root)},line={number}::{message}")
    return 1


def read_lines(path):
    with open(path, encoding="utf-8") as handle:
        return handle.read().splitlines()


def walk(root, matcher):
    for current, dirs, files in os.walk(root):
        dirs[:] = [name for name in dirs if name not in SKIP_DIRS]
        for name in files:
            if matcher(name):
                yield os.path.join(current, name)


YAML_SUFFIXES = (".yml", ".yaml")


def workflow_files(root):
    yield from walk(
        os.path.join(root, ".github", "workflows"), lambda n: n.endswith(YAML_SUFFIXES)
    )


def action_files(root):
    yield from walk(
        os.path.join(root, ".github", "actions"),
        lambda n: n in ("action.yml", "action.yaml"),
    )


def compose_files(root):
    yield from walk(root, lambda n: re.match(r"(docker-)?compose.*\.ya?ml$", n))
