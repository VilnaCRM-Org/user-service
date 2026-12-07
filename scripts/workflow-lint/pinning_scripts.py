"""Makefile, script and workflow-text image scanner of the supply-chain gate (#452)."""

import os
import re

from pinning_files import finding, read_lines, walk, workflow_files
from pinning_rules import image_problem
from pinning_shell import advance

IMAGE_VAR = re.compile(r"^(?:export\s+)?\w*_IMAGE\w*\s*[?:]?=\s*(?P<ref>\S+)")
SH_DEFAULT = re.compile(r"\$\{\w*_IMAGE\w*:?[-=](?P<ref>[^}]+)\}")
SH_ASSIGN = re.compile(
    r"(?:^|[\s;&|(])(?:(?:export|readonly|declare|local|typeset)\s+(?:-\w+\s+)*)*"
    r"\w*_IMAGE\w*=(?P<ref>\"[^\"]*\"|'[^']*'|[^\s;&|)]+)"
)
WORD_BREAK = frozenset(" \t;&|(<>")
LATEST = re.compile(r"[\w./-]+:latest(?![\w.-])")
OVERRIDABLE = (
    "an environment variable can override this image pin; "
    "assign it with readonly NAME_IMAGE=name:tag@sha256:<64 hex>"
)


def check_script_images(root):
    errors = 0
    scripts = os.path.join(root, "scripts")
    paths = [os.path.join(root, "Makefile")]
    paths += list(walk(scripts, lambda n: n.endswith(".sh")))
    paths += list(workflow_files(root))
    for path in filter(os.path.isfile, paths):
        for number, line in enumerate(read_lines(path), 1):
            errors += check_script_line(root, path, number, line)
    return errors


def strip_comment(line):
    """The line without its trailing shell comment: an unquoted `#` that starts a word.
    A line with ANSI-C quoting (`$'...'`) is returned unchanged: its quotes are not modelled.
    """
    if "$'" in line:
        return line
    quote, escaped = None, False
    for pos, char in enumerate(line):
        comment = char == "#" and not quote and not escaped
        if comment and (pos == 0 or line[pos - 1] in WORD_BREAK):
            return line[:pos]
        quote, escaped = advance(quote, escaped, char)
    return line


def line_problems(path, line):
    patterns = (SH_DEFAULT, SH_ASSIGN) if path.endswith(".sh") else (IMAGE_VAR,)
    problems = [
        image_problem(match.group("ref"))
        for pattern in patterns
        for match in pattern.finditer(line)
    ]
    if path.endswith(".sh") and SH_DEFAULT.search(line):
        problems.append(OVERRIDABLE)
    return [problem for problem in problems if problem]


def check_script_line(root, path, number, line):
    if line.lstrip().startswith("#"):
        return 0
    line = strip_comment(line)
    problems = line_problems(path, line)
    latest = LATEST.search(line)
    if latest and not problems:
        problems.append(f"floating image reference '{latest.group(0)}'")
    return sum(
        finding(root, path, number, problem) for problem in dict.fromkeys(problems)
    )
