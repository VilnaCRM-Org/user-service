"""Makefile, script and workflow-text image scanner of the supply-chain gate (#452)."""

import os
import re

from pinning_files import finding, read_lines, walk, workflow_files
from pinning_locate import all_scalars
from pinning_rules import image_problem
from pinning_shell import advance
from pinning_yaml import scan_yaml

IMAGE_VAR = re.compile(r"^(?:export\s+)?\w*_IMAGE\w*\s*[?:]?=\s*(?P<ref>\S+)")
SH_DEFAULT = re.compile(r"\$\{\w*_IMAGE\w*:?[-=](?P<ref>[^}]+)\}")
SH_ASSIGN = re.compile(
    r"(?:^|[\s;&|(])(?:(?:export|readonly|declare|local|typeset)\s+(?:-\w+\s+)*)*"
    r"\w*_IMAGE\w*=(?P<ref>\"[^\"]*\"|'[^']*'|[^\s;&|)]+)"
)
WORD_BREAK = frozenset(" \t;&|(<>")
LATEST = re.compile(r"[\w./-]+:latest(?![\w.-])")
MAKE_COMMENT = re.compile(r"(?<!\\)#")
OVERRIDABLE = (
    "an environment variable can override this image pin; "
    "assign it with readonly NAME_IMAGE=name:tag@sha256:<64 hex>"
)


def check_script_images(root):
    """Line-based scan of the Makefile and scripts/*.sh, YAML-aware scan of the workflows."""
    errors = 0
    scripts = os.path.join(root, "scripts")
    paths = [os.path.join(root, "Makefile")]
    paths += list(walk(scripts, lambda n: n.endswith(".sh")))
    for path in filter(os.path.isfile, paths):
        for number, line in enumerate(read_lines(path), 1):
            for problem in text_problems(path, line):
                errors += finding(root, path, number, problem)
    return errors + sum(
        scan_yaml(root, path, all_scalars, judge_scalar)
        for path in workflow_files(root)
    )


def strip_comment(line):
    """The line without its trailing shell comment: an unquoted `#` that starts a word, that is at
    the line start or follows a plain (unquoted, unescaped) word-break character."""
    quote, escaped, dollar, boundary = None, False, False, True
    for pos, char in enumerate(line):
        plain = not quote and not escaped
        if plain and char == "#" and boundary:
            return line[:pos]
        boundary = plain and char in WORD_BREAK
        quote, escaped = advance(quote, escaped, char, dollar)
        dollar = plain and char == "$" and not dollar
    return line


def strip_make_comment(line):
    """Make semantics: a recipe line (tab first) is shell text, any other line ends at the first
    `#` that no backslash escapes."""
    if line.startswith("\t"):
        return strip_comment(line)
    match = MAKE_COMMENT.search(line)
    return line[: match.start()] if match else line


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


def text_problems(path, line):
    """The distinct image problems of one line of a Makefile, script or workflow scalar."""
    if line.lstrip().startswith("#"):
        return []
    strip = (
        strip_comment if path.endswith((".sh", ".yml", ".yaml")) else strip_make_comment
    )
    line = strip(line)
    problems = line_problems(path, line)
    latest = LATEST.search(line)
    if latest and not problems:
        problems.append(f"floating image reference '{latest.group(0)}'")
    return list(dict.fromkeys(problems))


def judge_scalar(node, _lines):
    """The (line, problem) pairs of the lines of a scalar value; a folded scalar has no line map."""
    if not isinstance(node.value, str):
        return []
    block = node.style in ("|", ">")
    base = node.start_mark.line + (2 if block else 1)
    return [
        (base + (0 if node.style == ">" else index), problem)
        for index, text in enumerate(node.value.split("\n"))
        for problem in text_problems(".yml", text)
    ]
