"""Shell text helpers of the supply-chain gate (#452): logical-line joining and quote tracking.

The clone scanner uses them to inspect comments, here-documents and substitutions, and the image
scanner uses the quote tracking to strip comments. The gate does not model the shell.
"""


def join_continuation(lines, index, sep=""):
    """Returns (text, next index): the line at `index` joined with its backslash continuations.
    Bash does not continue a comment, so a comment line ending in a backslash ends there. A joined
    line break becomes `sep` (empty, as in bash, unless the caller asks otherwise).
    """
    parts = []
    while index < len(lines):
        line = lines[index]
        index += 1
        comment = not parts and line.lstrip().startswith("#")
        parts.append(line[:-1] + sep if line.endswith("\\") and not comment else line)
        if comment or not line.endswith("\\"):
            break
    return "".join(parts), index


def logical_lines(script, sep=""):
    """Yields (index of the first physical line, text) of each backslash-joined line of a script."""
    lines, index = script.split("\n"), 0
    while index < len(lines):
        first = index
        text, index = join_continuation(lines, index, sep)
        yield first, text


def advance(quote, escaped, char, after_dollar=False):
    """Returns the (quote, escaped) state after `char`; quote is None, "'", '"' or "$'" (ANSI-C
    quoting, where a backslash escapes the next character and `'` closes it). `after_dollar` is
    True when `char` follows an unquoted, unescaped `$`."""
    if escaped:
        return quote, False
    if char == "\\" and quote != "'":
        return quote, True
    if quote:
        return (None if char == quote[-1] else quote), False
    if char == "'" and after_dollar:
        return "$'", False
    return (char if char in "'\"" else None), False
