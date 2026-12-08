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
QUOTING = re.compile(r"[\"'\\$]")
GIT_WORD = re.compile(r"(?<![^\s;&|(])git(?![\w-])")
ANSI_QUOTE = re.compile(r"\$['\"]")
PROBLEM = (
    "git clone must use the canonical form 'git clone [--depth N] --branch <version tag> "
    "https://<url> [<dir>]' with exactly one --branch and no quotes, variables, substitutions "
    "or redirections"
)


def in_substitution(before):
    """True when the text before a match leaves a `$(` or a backtick substitution open."""
    return before.count("$(") > before.count(")") or before.count("`") % 2 == 1


def canonical_spans(text):
    """The (start, end) spans of the canonical clones of `text` (exactly one --branch option, and
    not inside a command substitution)."""
    return [
        match.span()
        for match in CANONICAL.finditer(text)
        if len(BRANCH_OPTION.findall(match.group(0))) == 1
        and not in_substitution(text[: match.start()])
    ]


def clone_words(text):
    """The number of `clone` words once quotes, backslashes and `$` are removed, as bash does."""
    return len(CLONE_WORD.findall(QUOTING.sub("", text)))


def has_foreign_clone(text, spaced):
    """True when the word `clone` stands anywhere outside a canonical clone, also when quotes,
    backslashes or a line continuation split it (`clo""ne`, `c'lone'`, `\\clone`, `cl\\` newline
    `one`), and when `git` meets ANSI-C quoting (`$'\\x63lone'` spells the word). `spaced` is the
    same logical line with its continuations joined by a space instead of nothing."""
    if GIT_WORD.search(text) and ANSI_QUOTE.search(text):
        return True
    spans = canonical_spans(text)
    words = list(CLONE_WORD.finditer(text))
    cleaned = clone_words(text)
    return (
        cleaned > len(words)
        or cleaned > clone_words(spaced)
        or any(
            not any(start <= word.start() < end for start, end in spans)
            for word in words
        )
    )


def judge_run(node, _lines):
    if not isinstance(node.value, str):
        return []
    base = node.start_mark.line + (2 if node.style in ("|", ">") else 1)
    spaced = [text for _, text in logical_lines(node.value, " ")]
    return [
        (base + (index if node.style == "|" else 0), PROBLEM)
        for (index, text), joined in zip(logical_lines(node.value), spaced)
        if has_foreign_clone(text, joined)
    ]


def check_git_clone(root):
    errors = sum(
        scan_yaml(root, path, workflow_runs, judge_run) for path in workflow_files(root)
    )
    return errors + sum(
        scan_yaml(root, path, action_runs, judge_run) for path in action_files(root)
    )
