"""`git clone` scanner of the supply-chain gate (#452): every clone names a literal version tag.

Fail closed: every `git clone` in the run text counts, wherever it stands (comment, here-document,
quoted string, substitution), and its words are read the way git reads them.
"""

import re

from pinning_files import action_files, workflow_files
from pinning_locate import action_runs, workflow_runs
from pinning_shell import logical_lines, segment, words
from pinning_yaml import scan_yaml

GLOBAL_WITH_VALUE = r"(?:-C|-c|--git-dir|--work-tree|--namespace)\s+\S+"
CLONE = re.compile(rf"\bgit(?:\s+(?:{GLOBAL_WITH_VALUE}|-\S+))*\s+clone\b")
LITERAL_TAG = re.compile(r"^v?\d+(\.\d+){1,3}([-+][\w.]+)?$")
LONG_WITH_VALUE = [
    "--template",
    "--origin",
    "--branch",
    "--upload-pack",
    "--reference",
    "--reference-if-able",
    "--separate-git-dir",
    "--depth",
    "--shallow-since",
    "--shallow-exclude",
    "--config",
    "--server-option",
    "--filter",
    "--jobs",
    "--bundle-uri",
    "--ref-format",
    "--revision",
]
SHORT_WITH_VALUE = {"-o", "-b", "-u", "-c", "-j"}


def takes_value(word):
    """True for an option whose value is the next word (git also accepts unambiguous prefixes)."""
    if word in SHORT_WITH_VALUE or word in LONG_WITH_VALUE:
        return True
    prefix = word.startswith("--") and "=" not in word and len(word) > 2
    return prefix and any(name.startswith(word) for name in LONG_WITH_VALUE)


def branch_option(arguments, position):
    """Returns (value, words used) when the word at `position` is --branch/-b, else None."""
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
        found = branch_option(arguments, position)
        if found:
            branch, position = found[0], position + found[1]
        else:
            position += 2 if takes_value(arguments[position]) else 1
    return branch


def clone_problem(arguments):
    if arguments is None:
        return "git clone cannot be parsed; write it with plain quoting and a literal --branch tag"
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
    for match in CLONE.finditer(text):
        yield clone_problem(words(segment(text, match.end())))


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
