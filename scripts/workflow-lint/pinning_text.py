"""Comment and continuation handling of the image scanner of the supply-chain gate (#452): Make
and shell text become logical lines without their comments. The gate does not model the shell.
"""

import re

from pinning_heredoc import HereDocument, heredocs
from pinning_shell import WORD_BREAK, Code, context, continued, step

MAKE_COMMENT = re.compile(r"(?<!\\)#")
RECIPE_PREFIX = re.compile(r"^[@+\-\s]*")


def make_lines(lines):
    """Yields (index of the first physical line, text, recipe) of each Makefile line joined with
    its backslash continuations. A recipe keeps its line breaks and loses the leading tab of each
    line, so the shell rules decide where its comments end; any other line joins with one space,
    as Make does. The `@`, `-` and `+` prefixes of a recipe are Make's, not the shell's, and
    Make passes each `$$` of a recipe to the shell as `$`.
    """
    index = 0
    while index < len(lines):
        first, line = index, lines[index]
        index += 1
        recipe = line.startswith("\t")
        parts = [RECIPE_PREFIX.sub("", line[1:]) if recipe else line]
        while continued(parts[-1]) and index < len(lines):
            following = lines[index]
            index += 1
            if recipe:
                parts.append(following.removeprefix("\t"))
            else:
                parts[-1] = parts[-1][:-1].rstrip()
                parts.append(following.lstrip())
        if recipe:
            yield first, "\n".join(parts).replace("$$", "$"), recipe
        else:
            yield first, " ".join(parts), recipe


def make_code(line):
    """A non-recipe Makefile line ends at the first `#` that no backslash escapes."""
    match = MAKE_COMMENT.search(line)
    return line[: match.start()] if match else line


class ShellScanner:
    """Comment stripping of shell text fed one physical line at a time. The quote stack and an
    open arithmetic expression carry across lines, and a backslash-newline outside single quotes
    joins the next line with the word-start and `$` state it interrupted."""

    def __init__(self):
        self.stack, self.code, self.plain, self.literal = [], [], [], []
        self.opened, self.depth = [], 0
        self.boundary, self.dollar = True, False

    def feed(self, line):
        """Consumes one physical line; returns its finished code, or None when it continues."""
        boundary, dollar, escaped, before = self.boundary, self.dollar, False, None
        for char in line:
            top = context(self.stack)
            plain = top in (None, "$(") and not escaped
            if plain and char == "#" and boundary:
                escaped = False
                break
            self.code.append(char)
            self.plain.append(plain)
            self.literal.append(top in ("'", "$'"))
            before = (boundary, dollar)
            boundary = plain and char in WORD_BREAK
            was_escaped = escaped
            escaped = step(self.stack, escaped, char, dollar)
            opens = (
                char == "(" and dollar and not was_escaped and top not in ("'", "$'")
            )
            boundary = boundary or opens  # a word starts after `$(` in any quotes
            self.plain[-1] = (
                plain or opens
            )  # `$(` is shell syntax even inside double quotes
            dollar = (
                char == "$"
                and not was_escaped
                and not dollar
                and top not in ("'", "$'")
            )
        if escaped:
            self.code.pop()
            self.plain.pop()
            self.literal.pop()
            self.boundary, self.dollar = before
            return None
        return self.finish()

    def finish(self):
        code = Code("".join(self.code), self.plain, self.literal)
        self.code, self.plain, self.literal = [], [], []
        self.opened, self.depth = heredocs(code, self.depth)
        self.boundary = context(self.stack) in (None, "$(")
        self.dollar = False
        return code


def shell_code_lines(text):
    """Yields (index of the first physical line, code) of each line of a shell text: comments
    removed, backslash continuations joined and quote and arithmetic state carried across lines.
    Each code carries the quoting of its characters. A here-document body is data: each of its
    lines is yielded as the shell reads it and its quotes do not reach the commands after its
    delimiter. A text that ends inside a continuation, in code or in a body, still yields its last
    line."""
    scanner, body, bodies, start = ShellScanner(), HereDocument(), [], None
    for index, line in enumerate(text.split("\n")):
        if bodies:
            finished = body.feed(bodies, index, line)
            yield from [finished] if finished else []
            continue
        start = index if start is None else start
        code = scanner.feed(line)
        if code is not None:
            yield start, code
            bodies += scanner.opened
            start = None
    yield from body.flush()
    if start is not None:
        yield start, scanner.finish()
