"""`git clone` scanner of the supply-chain gate (#452): every clone is written in one canonical form.

The scanner does not parse the shell. It is an allowlist that fails closed: every occurrence of the
word `clone` in the run text, wherever it stands (comment, here-document, quoted string,
substitution), must be the `clone` of text that matches the canonical form
`git clone [--depth N] --branch <version tag> https://<url> [<dir>]` exactly.
"""

import re

from pinning_files import action_files, workflow_files
from pinning_locate import action_runs, workflow_runs
from pinning_shell import logical_lines
from pinning_yaml import scan_yaml

TAG = r"v?\d+(?:\.\d+){1,3}(?:[-+][\w.]+)?"
OPTION = (
    r"(?:--depth[=\s]\d+|--single-branch|--no-tags|--quiet|-q"
    rf"|--branch[=\s]{TAG}|-b\s+{TAG})"
)
CANONICAL = re.compile(
    r"(?<![^\s;&|(])git\s+(?P<clone>clone)"
    rf"(?:\s+{OPTION})*"
    r"\s+https://[A-Za-z0-9._~/:@%+-]+"
    r"(?:\s+[A-Za-z0-9._/][A-Za-z0-9._/-]*)?"
    r"(?=;|\s*$|\s+(?:&&|\|\||;|\|))"
)
BRANCH_OPTION = re.compile(r"(?<!\S)(?:--branch|-b)(?=[=\s])")
CLONE_WORD = re.compile(r"(?<![\w-])clone(?![\w-])")
QUOTING = re.compile(r"[\"'\\]")
PROBLEM = (
    "git clone must use the canonical form 'git clone [--depth N] --branch <version tag> "
    "https://<url> [<dir>]' with exactly one --branch and no quotes, variables, substitutions "
    "or redirections"
)


def canonical_spans(text):
    """The (start, end) spans of the canonical clones of `text` (exactly one --branch option)."""
    return [
        match.span()
        for match in CANONICAL.finditer(text)
        if len(BRANCH_OPTION.findall(match.group(0))) == 1
    ]


def has_foreign_clone(text):
    """True when the word `clone` stands anywhere outside a canonical clone, also when quotes or
    backslashes split it (`clo""ne`, `c'lone'`, `\\clone`): bash removes them, so they are removed
    before counting, and canonical text holds none."""
    spans = canonical_spans(text)
    words = list(CLONE_WORD.finditer(text))
    unquoted = CLONE_WORD.findall(QUOTING.sub("", text))
    return len(unquoted) > len(words) or any(
        not any(start <= word.start() < end for start, end in spans) for word in words
    )


def judge_run(node, _lines):
    if not isinstance(node.value, str):
        return []
    base = node.start_mark.line + (2 if node.style in ("|", ">") else 1)
    return [
        (base + (index if node.style == "|" else 0), PROBLEM)
        for index, text in logical_lines(node.value)
        if has_foreign_clone(text)
    ]


def check_git_clone(root):
    errors = sum(
        scan_yaml(root, path, workflow_runs, judge_run) for path in workflow_files(root)
    )
    return errors + sum(
        scan_yaml(root, path, action_runs, judge_run) for path in action_files(root)
    )
