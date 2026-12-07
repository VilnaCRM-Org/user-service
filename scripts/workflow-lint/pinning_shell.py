"""Shell text helpers of the supply-chain gate (#452): command lines, here-documents, tokens, `-c` bodies."""

import os
import re
import shlex

SEPARATORS = re.compile(r"^[;&|()]+$")
SHELLS = {"bash", "sh", "dash", "zsh", "ksh"}
SHELL_COMMAND_FLAG = re.compile(r"^-[A-Za-z]*c[A-Za-z]*$")
HEREDOC = re.compile(
    r"(?<!<)<<(?P<dash>-?)\s*(?P<quote>['\"]?)\\?(?P<tag>[\w.-]+)(?P=quote)"
)


def join_continuation(lines, index):
    """Returns (text, next index): the line at `index` joined with its backslash continuations.
    Bash does not continue a comment, so a comment line ending in a backslash ends there.
    """
    parts = []
    while index < len(lines):
        line = lines[index]
        index += 1
        comment = not parts and line.lstrip().startswith("#")
        parts.append(line[:-1] if line.endswith("\\") and not comment else line)
        if comment or not line.endswith("\\"):
            break
    return " ".join(parts), index


def skip_heredocs(lines, index, text):
    """Returns the index after the bodies of the here-documents that `text` opens; an opener whose
    terminator never appears is not a here-document (for example `$((1<<2))`) and skips nothing.
    """
    for match in HEREDOC.finditer(text):
        tag = match.group("tag")
        for end in range(index, len(lines)):
            line = lines[end].lstrip("\t") if match.group("dash") else lines[end]
            if line == tag:
                index = end + 1
                break
    return index


def logical_lines(script):
    """Yields (index of the first physical line, text) of each command line of a shell script:
    comment lines are dropped, backslash continuations joined and here-document bodies skipped.
    """
    lines, index = script.split("\n"), 0
    while index < len(lines):
        first = index
        text, index = join_continuation(lines, index)
        if text.lstrip().startswith("#"):
            continue
        yield first, text
        index = skip_heredocs(lines, index, text)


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


def shell_bodies(command):
    """Yields the body of every `bash -c '...'` (or sh, dash, zsh, ksh) in the command."""
    for index, word in enumerate(command):
        if os.path.basename(word) not in SHELLS:
            continue
        previous = ""
        for offset in range(index + 1, len(command)):
            option = command[offset]
            if SHELL_COMMAND_FLAG.match(option) and offset + 1 < len(command):
                yield command[offset + 1]
                break
            if not option.startswith("-") and previous not in ("-o", "-O"):
                break
            previous = option
