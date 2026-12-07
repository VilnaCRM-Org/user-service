"""File scanners of the supply-chain gate (#452): one check per kind of pinned reference."""

import os
import re

from pinning_rules import image_problem, uses_problem

SKIP_DIRS = {".git", "node_modules", "vendor", "var"}
USES_LINE = re.compile(
    r"^\s*(?:-\s+)?uses:\s*(?P<ref>[^\s#]+)\s*(?:#\s*(?P<comment>.*))?$"
)
FROM_LINE = re.compile(
    r"^\s*FROM\s+(?:--\S+\s+)*(?P<ref>\S+)(?:\s+AS\s+(?P<stage>\S+))?", re.IGNORECASE
)
IMAGE_LINE = re.compile(r"^\s*image:\s*(?P<ref>.+?)\s*(?:#.*)?$")
IMAGE_VAR = re.compile(r"^(?:export\s+)?\w*_IMAGE\w*\s*[?:]?=\s*(?P<ref>\S+)")
IMAGE_VAR_SH = re.compile(r"\b\w*_IMAGE\w*:-(?P<ref>[^}]+)\}")
LATEST = re.compile(r"[\w./-]+:latest\b")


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


def check_uses(root):
    errors = 0
    paths = os.path.join(root, ".github")
    for path in walk(paths, lambda n: n.endswith((".yml", ".yaml"))):
        relative = os.path.relpath(path, paths)
        if not relative.startswith(("workflows", "actions")):
            continue
        for number, line in enumerate(read_lines(path), 1):
            match = USES_LINE.match(line)
            problem = match and uses_problem(
                match.group("ref").strip("'\""), match.group("comment")
            )
            errors += finding(root, path, number, problem) if problem else 0
    return errors


def check_git_clone(root):
    errors = 0
    for path in walk(
        os.path.join(root, ".github", "workflows"),
        lambda n: n.endswith((".yml", ".yaml")),
    ):
        text = "\n".join(read_lines(path)).replace("\\\n", " ")
        for number, line in enumerate(text.splitlines(), 1):
            if re.search(r"\bgit\s+clone\b", line) and not re.search(
                r"\s(--branch|-b)[\s=]", line
            ):
                errors += finding(
                    root,
                    path,
                    number,
                    "git clone without --branch clones a floating default branch",
                )
    return errors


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
