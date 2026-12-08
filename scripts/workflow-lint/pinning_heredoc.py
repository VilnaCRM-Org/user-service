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
    """The body of the oldest open here-document. An unquoted delimiter lets the outer shell join
    a backslash-newline in the body, so such lines are judged together. A quoted one does not,
    but a shell reading the body (`sh`, `bash`) may still join it, unless the backslash ends a
    comment or stands in single quotes, and the gate cannot tell such a reader from `cat`; so it fails
    closed and judges a quoted body joined, and again from each later line on. A quoted delimiter is matched on
    the line as written, since the outer shell does not join that body."""

    def __init__(self):
        self.pending, self.lines, self.quoted = [], [], False

    def feed(self, bodies, index, line):
        """Consumes one body line; returns the (start, text) pairs of the body text it finishes."""
        word, tabs, self.quoted = bodies[0]
        if self.quoted and ends(line, word, tabs):
            bodies.pop(0)
            return self.take()
        self.lines.append((index, line))
        if continued(line):
            self.pending.append(line[:-1])
            return []
        self.pending.append(line)
        if not self.quoted and ends("".join(self.pending), word, tabs):
            bodies.pop(0)
            self.pending, self.lines = [], []
            return []
        return self.take()

    def take(self):
        """The (start, text) pairs of the pending body text, as `flush` yields them; starts a new
        line, which leaves the buffers they are made from as they stand."""
        finished = self.flush()
        self.pending, self.lines = [], []
        return finished

    def flush(self):
        """Yields the (start, text) pairs of the pending body text: the joined text and, for a
        quoted body joined over several lines, the text joined from each later line on, as a
        reader that does not join at that break would start a new line there. The pairs are
        made one at a time from the buffers as they stand, so only one suffix is held at once.
        """
        return suffixes(self.pending, self.lines, self.quoted)


def suffixes(pending, lines, quoted):
    """Yields (start, text) of the joined body text and, when quoted, of each later suffix."""
    if not pending:
        return
    for k in range(len(lines) if quoted else 1):
        yield lines[k][0], Code("".join(pending[k:]))


def ends(text, word, tabs):
    """Whether a body line is the delimiter line of its here-document."""
    return (text.lstrip("\t") if tabs else text) == word
