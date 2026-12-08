"""`uses:` and workflow image scanners of the supply-chain gate (#452)."""

import re

import yaml
from pinning_files import action_files, workflow_files
from pinning_images import judge_image
from pinning_locate import action_images, action_uses, workflow_images, workflow_uses
from pinning_rules import uses_problem
from pinning_yaml import scan_yaml

COMMENT = re.compile(r"[\s,}\]]*#\s*(?P<text>.*)")


def judge_uses(node, lines):
    number = node.start_mark.line + 1
    if not isinstance(node, yaml.ScalarNode):
        return [(number, "'uses' must be a single string reference")]
    rest = lines[node.end_mark.line][node.end_mark.column :]
    comment = COMMENT.match(rest)
    problem = uses_problem(node.value, comment.group("text") if comment else None)
    return [(number, problem)] if problem else []


def judge_action_image(node, lines):
    """A `docker://` image of a Docker action is judged like a `docker://` uses; a local one is exempt."""
    if isinstance(node, yaml.ScalarNode) and not node.value.startswith("docker://"):
        return []
    return judge_uses(node, lines)


def check_uses(root):
    errors = sum(
        scan_yaml(root, path, workflow_uses, judge_uses)
        for path in workflow_files(root)
    )
    for path in action_files(root):
        errors += scan_yaml(root, path, action_uses, judge_uses)
        errors += scan_yaml(root, path, action_images, judge_action_image)
    return errors


def check_workflow_images(root):
    """Job containers and service containers of the workflows run an image like a compose service."""
    return sum(
        scan_yaml(root, path, workflow_images, judge_image)
        for path in workflow_files(root)
    )
