"""Comment and continuation handling of the image scanner of the supply-chain gate (#452): Make
and shell text become logical lines without their comments. The gate does not model the shell.
"""

import re

from pinning_shell import advance

WORD_BREAK = frozenset(" \t;&|(<>")
MAKE_COMMENT = re.compile(r"(?<!\\)#")
HEREDOC = re.compile(
    r"(?<!<)<<(?!<)(?P<dash>-?)[ \t]*"
    r"(?P<word>(?:[^\s;&|<>()'\"\\]|\\.|'[^']*'|\"(?:[^\"\\]|\\.)*\")+)"
)
QUOTED_PART = re.compile(r"\\(.)|'([^']*)'|\"((?:[^\"\\]|\\.)*)\"")
DOUBLE_ESCAPE = re.compile(r"\\([$`\"\\])")
RECIPE_PREFIX = re.compile(r"^[@+\-\s]*")


def continued(line):
    """True when the line ends in an odd number of backslashes, which escape its line break."""
    return (len(line) - len(line.rstrip("\\"))) % 2 == 1


def make_lines(lines):
    """Yields (index of the first physical line, text, recipe) of each Makefile line joined with
    its backslash continuations. A recipe keeps its line breaks and loses the leading tab of each
    line, so the shell rules decide where its comments end; any other line joins with one space,
    as Make does. The `@`, `-` and `+` prefixes of a recipe are Make's, not the shell's.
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


class Code(str):
    """A line of shell code with, for each character, whether it stands outside quotes and
    escapes."""

    def __new__(cls, text, plain=None):
        code = super().__new__(cls, text)
        code.plain = list(plain) if plain is not None else [True] * len(text)
        return code


class ShellScanner:
    """Comment stripping of shell text fed one physical line at a time. The quote state and an
    open arithmetic expression carry across lines, and a backslash-newline outside single quotes
    joins the next line with the word-start and `$` state it interrupted."""

    def __init__(self):
        self.quote, self.code, self.plain = None, [], []
        self.opened, self.depth = [], 0
        self.boundary, self.dollar = True, False

    def feed(self, line):
        """Consumes one physical line; returns its finished code, or None when it continues."""
        boundary, dollar, escaped, before = self.boundary, self.dollar, False, None
        for char in line:
            plain = not self.quote and not escaped
            if plain and char == "#" and boundary:
                escaped = False
                break
            self.code.append(char)
            self.plain.append(plain)
            before = (boundary, dollar)
            boundary = plain and char in WORD_BREAK
            self.quote, escaped = advance(self.quote, escaped, char, dollar)
            dollar = plain and char == "$" and not dollar
        if escaped and self.quote != "'":
            self.code.pop()
            self.plain.pop()
            self.boundary, self.dollar = before
            return None
        return self.finish()

    def finish(self):
        code = Code("".join(self.code), self.plain)
        self.code, self.plain = [], []
        self.opened, self.depth = heredocs(code, self.depth)
        self.boundary, self.dollar = not self.quote, False
        return code


def delimiter(word):
    """The here-document delimiter a word names, after the shell's quote removal, and whether
    any part of it was quoted, which keeps the body from expansion."""
    unquoted = QUOTED_PART.sub(
        lambda part: part.group(1)
        or part.group(2)
        or DOUBLE_ESCAPE.sub(r"\1", part.group(3) or ""),
        word,
    )
    return unquoted, any(char in word for char in "'\"\\")


def opens_arithmetic(code, index):
    """True when an unquoted `((` at index starts a command or follows `$`."""
    return (
        code.plain[index]
        and code.startswith("((", index)
        and (index == 0 or code[index - 1] in WORD_BREAK | {"$"})
    )


def arithmetic(code, depth):
    """The indexes of a line of code inside `((...))` or `$((...))`, where `<<` is a shift, and
    the paren depth an expression left open carries to the next line."""
    inside = set()
    for index, char in enumerate(code):
        if depth or opens_arithmetic(code, index):
            inside.add(index)
            depth += {"(": 1, ")": -1}.get(char, 0)
    return inside, depth


def heredocs(code, depth):
    """The (delimiter, strip tabs, quoted) of each here-document a line of code opens, and the
    arithmetic depth after it: a `<<` outside quotes, escapes and arithmetic opens one; a quoted
    `<<` is text and an arithmetic `<<` a shift."""
    shifts, depth = arithmetic(code, depth)
    opened = [
        (*delimiter(match.group("word")), match.group("dash") == "-")
        for match in HEREDOC.finditer(code)
        if all(code.plain[match.start() : match.start() + 2])
        and match.start() not in shifts
    ]
    return [(word, tabs, quoted) for word, quoted, tabs in opened], depth


class HereDocument:
    """The body of the oldest open here-document. An unquoted delimiter lets the shell join a
    backslash-newline in the body, so such lines are judged together; a quoted one keeps each
    line as written."""

    def __init__(self):
        self.pending, self.start = [], None

    def feed(self, bodies, index, line):
        """Consumes one body line; returns (start, text) of a finished body line or None."""
        word, tabs, quoted = bodies[0]
        self.start = index if self.start is None else self.start
        if not quoted and continued(line):
            self.pending.append(line[:-1])
            return None
        text = "".join(self.pending) + line
        start, self.pending, self.start = self.start, [], None
        if (text.lstrip("\t") if tabs else text) == word:
            bodies.pop(0)
            return None
        return start, Code(text)


def shell_code_lines(text):
    """Yields (index of the first physical line, code) of each line of a shell text: comments
    removed, backslash continuations joined and quote and arithmetic state carried across lines.
    Each code carries the quoting of its characters. A here-document body is data: each of its
    lines is yielded as the shell reads it and its quotes do not reach the commands after its
    delimiter. A text that ends inside a continuation still yields its last line."""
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
    if start is not None:
        yield start, scanner.finish()
