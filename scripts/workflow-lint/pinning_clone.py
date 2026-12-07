"""`git clone` scanner of the supply-chain gate (#452): a workflow clone names a literal version tag."""

import os
import re

from pinning_files import action_files, workflow_files
from pinning_locate import action_runs, workflow_runs
from pinning_shell import commands, logical_lines, shell_bodies, tokens
from pinning_yaml import scan_yaml

GLOBAL_WITH_VALUE = {"-C", "-c", "--git-dir", "--work-tree", "--namespace"}
LITERAL_TAG = re.compile(r"^v?\d+(\.\d+){1,3}([-+][\w.]+)?$")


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


def option_value(arguments, position):
    """Returns (value, words used) of the --branch/-b option that starts at `position`, else None."""
    word = arguments[position]
    following = arguments[position + 1] if position + 1 < len(arguments) else ""
    if word in ("--branch", "-b"):
        return following, 2
    if word.startswith("--branch="):
        return word.partition("=")[2], 1
    if re.match(r"-b.", word):
        return word[2:], 1
    return None


def branch_of(arguments):
    """The effective --branch value (git uses the last one); options end at `--`."""
    branch, position = None, 0
    while position < len(arguments) and arguments[position] != "--":
        found = option_value(arguments, position)
        branch = found[0] if found else branch
        position += found[1] if found else 1
    return branch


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
        for body in shell_bodies(command):
            for _, line in logical_lines(body):
                yield from clone_problems(line)


def judge_run(node, _lines):
    if not isinstance(node.value, str):
        return []
    base = node.start_mark.line + (2 if node.style in ("|", ">") else 1)
    found = []
    for index, text in logical_lines(node.value):
        number = base + (index if node.style == "|" else 0)
        found.extend((number, problem) for problem in clone_problems(text) if problem)
    return found


def check_git_clone(root):
    errors = sum(
        scan_yaml(root, path, workflow_runs, judge_run) for path in workflow_files(root)
    )
    return errors + sum(
        scan_yaml(root, path, action_runs, judge_run) for path in action_files(root)
    )
