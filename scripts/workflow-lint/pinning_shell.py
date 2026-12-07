"""Shell text helpers of the supply-chain gate (#452): logical lines, quote state, command segments.

The gate does not model the shell: it inspects the text of every line, comments, here-documents and
substitutions included.
"""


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
    return "".join(parts), index


def logical_lines(script):
    """Yields (index of the first physical line, text) of each backslash-joined line of a script."""
    lines, index = script.split("\n"), 0
    while index < len(lines):
        first = index
        text, index = join_continuation(lines, index)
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
