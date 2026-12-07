"""`git clone` scanner of the supply-chain gate (#452): a workflow clone names a literal version tag."""

import os
import re
import shlex

from pinning_files import walk
from pinning_yaml import scan_yaml

GLOBAL_WITH_VALUE = {"-C", "-c", "--git-dir", "--work-tree", "--namespace"}
SEPARATORS = re.compile(r"^[;&|()]+$")
LITERAL_TAG = re.compile(r"^v?\d+(\.\d+){1,3}([-+][\w.]+)?$")


def logical_lines(script):
    """Yields (index of the first physical line, text) of each backslash-continued logical line."""
    first, parts = None, []
    for index, line in enumerate(script.split("\n")):
        first = index if first is None else first
        if line.endswith("\\"):
            parts.append(line[:-1])
            continue
        yield first, " ".join(parts + [line])
        first, parts = None, []
    if parts:
        yield first, " ".join(parts)


def tokens(text):
    lexer = shlex.shlex(text, posix=True, punctuation_chars=True)
    lexer.whitespace_split = True
    try:
        return list(lexer)
    except ValueError:
        return text.split()


def commands(words):
    current = []
    for word in words:
        if SEPARATORS.match(word):
            yield current
            current = []
        else:
            current.append(word)
    yield current


def clone_arguments(command):
    """Yields the arguments that follow `clone` of every `git [global options] clone` in the command."""
    for index, word in enumerate(command):
        if os.path.basename(word) != "git":
            continue
        position = index + 1
        while position < len(command) and command[position].startswith("-"):
            position += 2 if command[position] in GLOBAL_WITH_VALUE else 1
        if position < len(command) and command[position] == "clone":
            yield command[position + 1 :]


def branch_of(arguments):
    for position, word in enumerate(arguments):
        if word in ("--branch", "-b"):
            return arguments[position + 1] if position + 1 < len(arguments) else ""
        if word.startswith("--branch="):
            return word.partition("=")[2]
    return None


def clone_problem(arguments):
    branch = branch_of(arguments)
    if branch is None:
        return "git clone without --branch clones a floating default branch"
    if not LITERAL_TAG.match(branch):
        return (
            f"git clone --branch '{branch}' must be a literal version tag such as v1.2.3, "
            "not a branch or a variable"
        )
    return None


def clone_problems(text):
    for command in commands(tokens(text)):
        for arguments in clone_arguments(command):
            yield clone_problem(arguments)


def judge_run(_key, node, _lines):
    if not isinstance(node.value, str):
        return []
    base = node.start_mark.line + (2 if node.style in ("|", ">") else 1)
    found = []
    for index, text in logical_lines(node.value):
        number = base + (index if node.style == "|" else 0)
        problems = [] if text.lstrip().startswith("#") else clone_problems(text)
        found.extend((number, problem) for problem in problems if problem)
    return found


def check_git_clone(root):
    errors = 0
    github = os.path.join(root, ".github")
    for path in walk(github, lambda n: n.endswith((".yml", ".yaml"))):
        if os.path.relpath(path, github).startswith(("workflows", "actions")):
            errors += scan_yaml(root, path, {"run"}, judge_run)
    return errors
