"""Comment and continuation handling of the image scanner of the supply-chain gate (#452): Make
and shell text become logical lines without their comments. The gate does not model the shell.
"""

import re

from pinning_shell import advance

WORD_BREAK = frozenset(" \t;&|(<>")
MAKE_COMMENT = re.compile(r"(?<!\\)#")
HEREDOC = re.compile(
    r"(?<!<)<<(?!<)(?P<dash>-?)[ \t]*"
    r"(?:(?P<q>['\"])(?P<quoted>[^'\"\n]+)(?P=q)|\\?(?P<bare>[^\s;&|<>()'\"]+))"
)


def continued(line):
    """True when the line ends in an odd number of backslashes, which escape its line break."""
    return (len(line) - len(line.rstrip("\\"))) % 2 == 1


def make_lines(lines):
    """Yields (index of the first physical line, text, recipe) of each Makefile line joined with
    its backslash continuations. A recipe keeps its line breaks and loses the leading tab of each
    line, so the shell rules decide where its comments end; any other line joins with one space,
    as Make does."""
    index = 0
    while index < len(lines):
        first, line = index, lines[index]
        index += 1
        recipe = line.startswith("\t")
        parts = [line[1:] if recipe else line]
        while continued(parts[-1]) and index < len(lines):
            following = lines[index]
            index += 1
            if recipe:
                parts.append(following.removeprefix("\t"))
            else:
                parts[-1] = parts[-1][:-1].rstrip()
                parts.append(following.lstrip())
        yield first, ("\n" if recipe else " ").join(parts), recipe


def make_code(line):
    """A non-recipe Makefile line ends at the first `#` that no backslash escapes."""
    match = MAKE_COMMENT.search(line)
    return line[: match.start()] if match else line


class ShellScanner:
    """Comment stripping of shell text fed one physical line at a time. The quote state carries
    across lines, and a backslash-newline outside single quotes joins the next line with the
    word-start and `$` state it interrupted."""

    def __init__(self):
        self.quote, self.code, self.plain = None, [], []
        self.opened = []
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
        code, self.code = "".join(self.code), []
        self.opened, self.plain = heredocs(code, self.plain), []
        self.boundary, self.dollar = not self.quote, False
        return code


def heredocs(code, plain):
    """The (delimiter, strip tabs) of each here-document a line of code opens: a `<<` outside
    quotes and escapes; a quoted `<<` is text."""
    return [
        (match.group("quoted") or match.group("bare"), match.group("dash") == "-")
        for match in HEREDOC.finditer(code)
        if all(plain[match.start() : match.start() + 2])
    ]


def shell_code_lines(text):
    """Yields (index of the first physical line, code) of each line of a shell text: comments
    removed, backslash continuations joined and quote state carried across lines. A
    here-document body is data: each of its lines is yielded as written and its quotes do not
    reach the commands after its delimiter. A text that ends inside a continuation still yields
    its last line."""
    scanner, bodies, start = ShellScanner(), [], None
    for index, line in enumerate(text.split("\n")):
        if bodies:
            delimiter, tabs = bodies[0]
            if (line.lstrip("\t") if tabs else line) == delimiter:
                bodies.pop(0)
            else:
                yield index, line
            continue
        start = index if start is None else start
        code = scanner.feed(line)
        if code is not None:
            yield start, code
            bodies += scanner.opened
            start = None
    if start is not None:
        yield start, scanner.finish()
