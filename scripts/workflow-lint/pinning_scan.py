"""`uses:` scanner of the supply-chain gate (#452)."""

import os
import re

import yaml
from pinning_files import walk
from pinning_rules import uses_problem
from pinning_yaml import scan_yaml

COMMENT = re.compile(r"\s*#\s*(?P<text>.*)")


def judge_uses(_key, node, lines):
    number = node.start_mark.line + 1
    if not isinstance(node, yaml.ScalarNode):
        return [(number, "'uses' must be a single string reference")]
    rest = lines[node.end_mark.line][node.end_mark.column :]
    comment = COMMENT.match(rest)
    problem = uses_problem(node.value, comment.group("text") if comment else None)
    return [(number, problem)] if problem else []


def check_uses(root):
    errors = 0
    github = os.path.join(root, ".github")
    for path in walk(github, lambda n: n.endswith((".yml", ".yaml"))):
        if os.path.relpath(path, github).startswith(("workflows", "actions")):
            errors += scan_yaml(root, path, {"uses"}, judge_uses)
    return errors
