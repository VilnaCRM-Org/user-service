"""Image scanners of the supply-chain gate (#452): compose, Dockerfiles, Makefile, scripts and workflows."""

import os
import re

import yaml
from pinning_files import finding, read_lines, walk
from pinning_rules import image_problem
from pinning_yaml import scan_yaml

FROM_LINE = re.compile(
    r"^\s*FROM\s+(?:--\S+\s+)*(?P<ref>\S+)(?:\s+AS\s+(?P<stage>\S+))?", re.IGNORECASE
)
IMAGE_VAR = re.compile(r"^(?:export\s+)?\w*_IMAGE\w*\s*[?:]?=\s*(?P<ref>\S+)")
SH_DEFAULT = re.compile(r"\b\w*_IMAGE\w*:?-(?P<ref>[^}]+)\}")
SH_ASSIGN = re.compile(
    r"(?:^|[\s;&|(])(?:(?:export|readonly|declare|local|typeset)\s+(?:-\w+\s+)*)*"
    r"\w*_IMAGE\w*=(?P<ref>\"[^\"]*\"|'[^']*'|\S+)"
)
LATEST = re.compile(r"[\w./-]+:latest(?![\w.-])")


def judge_image(_key, node, _lines):
    number = node.start_mark.line + 1
    if not isinstance(node, yaml.ScalarNode):
        return [(number, "'image' must be a single string reference")]
    problem = image_problem(node.value)
    return [(number, problem)] if problem else []


def check_compose(root):
    return sum(
        scan_yaml(root, path, {"image"}, judge_image)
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


def check_script_images(root):
    errors = 0
    scripts = os.path.join(root, "scripts")
    paths = [os.path.join(root, "Makefile")] + list(
        walk(scripts, lambda n: n.endswith(".sh"))
    )
    paths += list(
        walk(
            os.path.join(root, ".github", "workflows"),
            lambda n: n.endswith((".yml", ".yaml")),
        )
    )
    for path in filter(os.path.isfile, paths):
        for number, line in enumerate(read_lines(path), 1):
            errors += check_script_line(root, path, number, line)
    return errors


def check_script_line(root, path, number, line):
    if line.lstrip().startswith("#"):
        return 0
    patterns = (SH_DEFAULT, SH_ASSIGN) if path.endswith(".sh") else (IMAGE_VAR,)
    problems = [
        image_problem(match.group("ref"))
        for pattern in patterns
        for match in pattern.finditer(line)
    ]
    problems = [problem for problem in problems if problem]
    latest = LATEST.search(line)
    if latest and not problems:
        problems.append(f"floating image reference '{latest.group(0)}'")
    return sum(
        finding(root, path, number, problem) for problem in dict.fromkeys(problems)
    )
