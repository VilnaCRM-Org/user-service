"""Makefile, script and workflow-text image scanner of the supply-chain gate (#452)."""

import os
import re
from collections import Counter

import yaml
from pinning_files import action_files, finding, read_lines, walk, workflow_files
from pinning_locate import action_runs, all_scalars, workflow_runs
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
    """Scans the Makefile line by line, scripts/*.sh as shell text and the workflows and local
    actions YAML-aware: `run` scalars as shell text, every other scalar as its decoded value.
    """
    errors = 0
    scripts = os.path.join(root, "scripts")
    for path in filter(os.path.isfile, [os.path.join(root, "Makefile")]):
        for index, line in make_lines(read_lines(path)):
            for problem in text_problems(path, line):
                errors += finding(root, path, index + 1, problem)
    for path in walk(scripts, lambda n: n.endswith(".sh")):
        for index, code in shell_code_lines("\n".join(read_lines(path))):
            for problem in code_problems(path, code):
                errors += finding(root, path, index + 1, problem)
    errors += sum(scan_text(root, path, workflow_runs) for path in workflow_files(root))
    return errors + sum(
        scan_text(root, path, action_runs) for path in action_files(root)
    )


def make_lines(lines):
    """Yields (index of the first physical line, text) of each Makefile line joined with its
    backslash continuations: a recipe keeps shell semantics (the break and the next line's leading
    tab vanish), any other line joins with one space, as Make does."""
    index = 0
    while index < len(lines):
        first, line = index, lines[index]
        index += 1
        recipe = line.startswith("\t")
        while line.endswith("\\") and index < len(lines):
            following = lines[index]
            index += 1
            if recipe:
                line = line[:-1] + following.removeprefix("\t")
            else:
                line = line[:-1].rstrip() + " " + following.lstrip()
        yield first, line


def scan_text(root, path, runs):
    """Judges every scalar of a YAML file. A `run` scalar that only one place references is shell
    text; a scalar an alias shares between a `run` and another value is judged both ways.
    """
    roles = {}

    def locate(document):
        shared = references(document)
        roles.update(
            (id(node), ("shell",) if shared[id(node)] == 1 else ("shell", "value"))
            for node in runs(document)
        )
        return all_scalars(document)

    def judge(node, _lines):
        return list(
            dict.fromkeys(
                pair
                for role in roles.get(id(node), ("value",))
                for pair in judge_scalar(node, role == "shell")
            )
        )

    return scan_yaml(root, path, locate, judge)


def references(document):
    """How many mapping or sequence slots refer to each node; a collection is walked once."""
    counts, seen, pending = Counter({id(document): 1}), set(), [document]
    while pending:
        node = pending.pop()
        if id(node) in seen or isinstance(node, yaml.ScalarNode):
            continue
        seen.add(id(node))
        children = (
            node.value
            if isinstance(node, yaml.SequenceNode)
            else [part for pair in node.value for part in pair]
        )
        counts.update(id(child) for child in children)
        pending.extend(children)
    return counts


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
    """The distinct image problems of one Makefile line."""
    return code_problems(path, strip_make_comment(line))


def code_problems(path, code):
    """The distinct image problems of one line of code, comments already removed."""
    problems = line_problems(path, code)
    latest = LATEST.search(code)
    if latest and not problems:
        problems.append(f"floating image reference '{latest.group(0)}'")
    return list(dict.fromkeys(problems))


def shell_code_lines(text):
    """Yields (index of the first physical line, code) of each line of a shell text: comments
    removed, backslash continuations joined and quote state carried across lines, so a `#` in a
    quoted argument that spans lines stays content."""
    quote, escaped, dollar, boundary, comment = None, False, False, True, False
    index, start, code, before = 0, 0, [], True
    for char in text + "\n":
        if char == "\n":
            index += 1
            if escaped and not comment and quote != "'":
                code.pop()
                escaped, boundary = False, before
                continue
            yield start, "".join(code)
            start, code, comment, escaped = index, [], False, False
            boundary, dollar = not quote, False
            continue
        if comment:
            continue
        plain = not quote and not escaped
        if plain and char == "#" and boundary:
            comment = True
            continue
        code.append(char)
        before, boundary = boundary, plain and char in WORD_BREAK
        quote, escaped = advance(quote, escaped, char, dollar)
        dollar = plain and char == "$" and not dollar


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
        for problem in code_problems(".yml", code)
    ]
