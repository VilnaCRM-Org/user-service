"""Shell text helpers of the supply-chain gate (#452): logical lines, quote state, command segments.

The gate does not model the shell. It finds a command by its text anywhere in a script and cuts the
words after it at the first unquoted terminator, so comments, here-documents and substitutions are
all inspected.
"""

import shlex

TERMINATORS = ";&|)`"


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


def logical_lines(script):
    """Yields (index of the first physical line, text) of each backslash-joined line of a script."""
    lines, index = script.split("\n"), 0
    while index < len(lines):
        first = index
        text, index = join_continuation(lines, index)
        yield first, text


def advance(quote, escaped, char):
    """Returns the (quote, escaped) state after `char`; quote is None, "'" or '"'."""
    if escaped:
        return quote, False
    if char == "\\" and quote != "'":
        return quote, True
    if quote:
        return (None if char == quote else quote), False
    return (char if char in "'\"" else None), False


def quote_state(text, end):
    quote, escaped = None, False
    for char in text[:end]:
        quote, escaped = advance(quote, escaped, char)
    return quote


def ends_comment_or_command(text, pos, start):
    char = text[pos]
    comment = char == "#" and (pos == start or text[pos - 1].isspace())
    return char in TERMINATORS or comment


def segment(text, start):
    """The text from `start` up to the first unquoted shell terminator (or, when `start` lies inside
    a quoted string, up to the quote that closes it)."""
    outer = quote_state(text, start)
    quote, escaped = outer, False
    for pos in range(start, len(text)):
        if not outer and not quote and ends_comment_or_command(text, pos, start):
            return text[start:pos]
        quote, escaped = advance(quote, escaped, text[pos])
        if outer and not quote:
            return text[start:pos]
    return text[start:]


def words(text):
    """The shell words of `text`, or None when it cannot be parsed."""
    try:
        return shlex.split(text, posix=True)
    except ValueError:
        return None
