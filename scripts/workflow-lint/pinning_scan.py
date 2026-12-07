"""Workflow scanners of the supply-chain gate (#452): `uses:` references and `git clone`."""

import os
import re

from pinning_files import finding, read_lines, walk
from pinning_rules import uses_problem

USES_LINE = re.compile(
    r"^\s*(?:-\s+)?uses:\s*(?P<ref>[^\s#]+)\s*(?:#\s*(?P<comment>.*))?$"
)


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
