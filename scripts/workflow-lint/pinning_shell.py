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


def starts_comment(text, pos, start):
    return text[pos] == "#" and (pos == start or text[pos - 1].isspace())


def segment(text, start):
    """The text from `start` up to the first shell terminator or unquoted comment. A terminator cuts
    even inside quotes: a clone inside a quoted `$(...)` or `-c` body ends there, and a quoted option
    value holding one is no literal version tag anyway, so cutting can only fail closed. When `start`
    lies inside a quoted string, nested quotes are kept (a `$(...)` opens a new quoting context);
    only if the words then do not parse is the text cut at the last quote of the outer kind.
    """
    outer = quote_state(text, start)
    quote, escaped = None, False
    end = len(text)
    for pos in range(start, len(text)):
        unquoted = not outer and not quote
        if text[pos] in TERMINATORS or (unquoted and starts_comment(text, pos, start)):
            end = pos
            break
        quote, escaped = advance(quote, escaped, text[pos])
    raw = text[start:end]
    if outer and words(raw) is None and outer in raw:
        return raw[: raw.rindex(outer)]
    return raw


def words(text):
    """The shell words of `text`, or None when it cannot be parsed."""
    try:
        return shlex.split(text, posix=True)
    except ValueError:
        return None
