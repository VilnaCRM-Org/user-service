"""Image scanners of the supply-chain gate (#452): compose, Dockerfiles, Makefile, scripts and workflows."""

import os
import re

from pinning_files import finding, read_lines, walk
from pinning_rules import image_problem

FROM_LINE = re.compile(
    r"^\s*FROM\s+(?:--\S+\s+)*(?P<ref>\S+)(?:\s+AS\s+(?P<stage>\S+))?", re.IGNORECASE
)
IMAGE_LINE = re.compile(r"^\s*image:\s*(?P<ref>.+?)\s*(?:#.*)?$")
IMAGE_VAR = re.compile(r"^(?:export\s+)?\w*_IMAGE\w*\s*[?:]?=\s*(?P<ref>\S+)")
IMAGE_VAR_SH = re.compile(r"\b\w*_IMAGE\w*:-(?P<ref>[^}]+)\}")
LATEST = re.compile(r"[\w./-]+:latest\b")


def check_compose(root):
    errors = 0
    for path in walk(root, lambda n: re.match(r"(docker-)?compose.*\.ya?ml$", n)):
        for number, line in enumerate(read_lines(path), 1):
            match = IMAGE_LINE.match(line)
            problem = match and image_problem(match.group("ref"))
            errors += finding(root, path, number, problem) if problem else 0
    return errors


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
    match = (IMAGE_VAR_SH if path.endswith(".sh") else IMAGE_VAR).search(line)
    problem = match and image_problem(match.group("ref"))
    if not problem and LATEST.search(line):
        problem = f"floating image reference '{LATEST.search(line).group(0)}'"
    return finding(root, path, number, problem) if problem else 0
