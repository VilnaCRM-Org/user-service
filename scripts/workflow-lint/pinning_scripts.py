"""Makefile, script and workflow-text image scanner of the supply-chain gate (#452)."""

import os
import re

from pinning_files import action_files, finding, read_lines, walk, workflow_files
from pinning_locate import all_scalars
from pinning_roles import ACTION, WORKFLOW, scalar_roles
from pinning_rules import image_problem
from pinning_text import make_code, make_lines, shell_code_lines
from pinning_yaml import scan_yaml

IMAGE_VAR = re.compile(r"^(?:export\s+)?\w*_IMAGE\w*\s*[?:]?=\s*(?P<ref>\S+)")
SH_DEFAULT = re.compile(r"\$\{\w*_IMAGE\w*:?[-=](?P<ref>[^}]+)\}")
SH_ASSIGN = re.compile(
    r"(?:^|[\s;&|(])(?:(?:export|readonly|declare|local|typeset)\s+(?:-\w+\s+)*)*"
    r"(?P<name>\w*_IMAGE\w*)=(?P<ref>\"[^\"]*\"|'[^']*'|[^\s;&|)]+)"
)
LATEST = re.compile(r"[\w./-]+:latest(?![\w.-])")
OVERRIDABLE = (
    "an environment variable can override this image pin; "
    "assign it with readonly NAME_IMAGE=name:tag@sha256:<64 hex>"
)


def check_script_images(root):
    """Scans the Makefile with its recipes as shell text, scripts/*.sh as shell text and the
    workflows and local actions YAML-aware: `run` scalars as shell text, every other scalar as
    its decoded value. Shell text is judged by the shell assignment and default rules.
    """
    errors = 0
    scripts = os.path.join(root, "scripts")
    for path in filter(os.path.isfile, [os.path.join(root, "Makefile")]):
        for index, code, shell in makefile_code(read_lines(path)):
            for problem in code_problems(shell, code):
                errors += finding(root, path, index + 1, problem)
    for path in walk(scripts, lambda n: n.endswith(".sh")):
        for index, code in shell_code_lines("\n".join(read_lines(path))):
            for problem in code_problems(True, code):
                errors += finding(root, path, index + 1, problem)
    errors += sum(scan_text(root, path, WORKFLOW) for path in workflow_files(root))
    return errors + sum(scan_text(root, path, ACTION) for path in action_files(root))


def scan_text(root, path, table):
    """Judges every scalar of a YAML file once per role: as shell text where it is used as `run`
    text and as its decoded value where it is used anywhere else."""
    roles = {}

    def locate(document):
        roles.update(scalar_roles(document, table))
        return all_scalars(document)

    def judge(node, _lines):
        return list(
            dict.fromkeys(
                pair
                for role in sorted(roles.get(id(node), {"value"}))
                for pair in judge_scalar(node, role == "shell")
            )
        )

    return scan_yaml(root, path, locate, judge)


def line_problems(shell, line):
    """The image problems of one line of code: shell assignments and defaults whose separator and
    name stand outside quotes and escapes, and defaults whose `$` stands outside single quotes,
    when it is shell text; Make or YAML assignments otherwise."""
    if not shell:
        return [
            problem
            for match in IMAGE_VAR.finditer(line)
            if (problem := image_problem(match.group("ref")))
        ]
    plain = getattr(line, "plain", None) or [True] * len(line)
    literal = getattr(line, "literal", None) or [False] * len(line)
    defaults = [m for m in SH_DEFAULT.finditer(line) if not literal[m.start()]]
    matches = [
        *defaults,
        *(
            m
            for m in SH_ASSIGN.finditer(line)
            if all(plain[m.start() : m.start("name") + 1])
        ),
    ]
    problems = [image_problem(match.group("ref")) for match in matches]
    if defaults:
        problems.append(OVERRIDABLE)
    return [problem for problem in problems if problem]


def makefile_code(lines):
    """Yields (index, code, shell) of the Makefile: a recipe as shell text, any other line by
    Make rules."""
    for first, text, recipe in make_lines(lines):
        if recipe:
            yield from (
                (first + offset, code, True) for offset, code in shell_code_lines(text)
            )
        else:
            yield first, make_code(text), False


def code_problems(shell, code):
    """The distinct image problems of one line of code, comments already removed."""
    problems = line_problems(shell, code)
    latest = LATEST.search(code)
    if latest and not problems:
        problems.append(f"floating image reference '{latest.group(0)}'")
    return list(dict.fromkeys(problems))


def judge_scalar(node, shell):
    """The (line, problem) pairs of a scalar value; a folded scalar has no line map."""
    if not isinstance(node.value, str):
        return []
    block = node.style in ("|", ">")
    base = node.start_mark.line + (2 if block else 1)
    lines = shell_code_lines(node.value) if shell else enumerate(node.value.split("\n"))
    return [
        (base + (0 if node.style == ">" else index), problem)
        for index, code in lines
        for problem in code_problems(shell, code)
    ]
