"""Comment and continuation handling of the image scanner of the supply-chain gate (#452): Make
and shell text become logical lines without their comments. The gate does not model the shell.
"""

import re

from pinning_shell import advance

WORD_BREAK = frozenset(" \t;&|(<>")
MAKE_COMMENT = re.compile(r"(?<!\\)#")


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


def shell_code_lines(text):
    """Yields (index of the first physical line, code) of each line of a shell text: comments
    removed, backslash continuations joined and quote state carried across lines, so a `#` in a
    quoted argument that spans lines stays content; a text that ends inside a continuation still
    yields its last line."""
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
    if code:
        yield start, "".join(code)
