"""Here-document and arithmetic handling of the image scanner of the supply-chain gate (#452): which
`<<` opens a here-document, its delimiter after quote removal, and how its body is read.
"""

import re

from pinning_shell import WORD_BREAK, Code, continued

HEREDOC = re.compile(
    r"(?<!<)<<(?!<)(?P<dash>-?)[ \t]*"
    r"(?P<word>(?:[^\s;&|<>()'\"\\]|\\.|'[^']*'|\"(?:[^\"\\]|\\.)*\")+)"
)
QUOTED_PART = re.compile(r"\\(.)|'([^']*)'|\"((?:[^\"\\]|\\.)*)\"")
DOUBLE_ESCAPE = re.compile(r"\\([$`\"\\])")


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
            depth += {"(": 1, ")": -1}.get(char, 0) if code.plain[index] else 0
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

    def flush(self):
        """The (start, text) of a body line still joined at the end of the text, if any."""
        return [(self.start, Code("".join(self.pending)))] if self.pending else []
