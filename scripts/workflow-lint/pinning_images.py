"""Image scanners of the supply-chain gate (#452): compose files and Dockerfiles."""

import re

import yaml
from pinning_files import finding, read_lines, walk
from pinning_locate import compose_images
from pinning_rules import image_problem
from pinning_yaml import scan_yaml

FROM_LINE = re.compile(
    r"^\s*FROM\s+(?:--\S+\s+)*(?P<ref>\S+)(?:\s+AS\s+(?P<stage>\S+))?", re.IGNORECASE
)


def judge_image(node, _lines):
    number = node.start_mark.line + 1
    if not isinstance(node, yaml.ScalarNode):
        return [(number, "'image' must be a single string reference")]
    problem = image_problem(node.value)
    return [(number, problem)] if problem else []


def check_compose(root):
    return sum(
        scan_yaml(root, path, compose_images, judge_image)
        for path in walk(root, lambda n: re.match(r"(docker-)?compose.*\.ya?ml$", n))
    )


def check_dockerfiles(root):
    errors = 0
    for path in walk(
        root,
        lambda n: n == "Dockerfile"
        or n.startswith("Dockerfile.")
        or n.endswith(".Dockerfile"),
    ):
        stages = set()
        for number, line in enumerate(read_lines(path), 1):
            match = FROM_LINE.match(line)
            if not match:
                continue
            ref = match.group("ref")
            problem = (
                None
                if ref.lower() in stages or ref == "scratch"
                else image_problem(ref)
            )
            errors += finding(root, path, number, problem) if problem else 0
            stages.add((match.group("stage") or "").lower())
    return errors
