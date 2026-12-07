"""Shell text helpers of the supply-chain gate (#452): logical-line joining and quote tracking.

The clone scanner uses them to inspect comments, here-documents and substitutions, and the image
scanner uses the quote tracking to strip comments. The gate does not model the shell.
"""

WORD_BREAK = frozenset(" \t;&|(<>")


def continued(line):
    """True when the line ends in an odd number of backslashes, which escape its line break."""
    return (len(line) - len(line.rstrip("\\"))) % 2 == 1


class Code(str):
    """A line of shell code with, for each character, whether it stands outside quotes and
    escapes (`plain`) and whether it stands inside single or `$'` quotes (`literal`)."""

    def __new__(cls, text, plain=None, literal=None):
        code = super().__new__(cls, text)
        code.plain = list(plain) if plain is not None else [True] * len(text)
        code.literal = list(literal) if literal is not None else [False] * len(text)
        return code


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


QUOTES = ("'", "$'", '"')


def context(stack):
    """The innermost quoting of a quote stack: None or `$(` for shell code, else the quote."""
    return stack[-1][0] if stack else None


def step(stack, escaped, char, dollar):
    """Updates the quote stack for `char` and returns whether the next character is escaped. The
    stack holds `'`, `"`, `$'` (ANSI-C quoting) and `$(` (command substitution, which is shell code
    again even inside double quotes, with its paren depth). `dollar` is True when `char` follows
    an unescaped `$` outside single quotes."""
    top = context(stack)
    if escaped:
        return False
    if char == "\\" and top != "'":
        return True
    if top in QUOTES and char == top[-1]:
        stack.pop()
    elif char == "(" and dollar and top != "'" and top != "$'":
        stack.append(["$(", 1])
    elif top is None or top == "$(":
        code_step(stack, char, dollar)
    return False


def code_step(stack, char, dollar):
    """Opens a quote, or tracks the parens of a command substitution, at `char` of shell code."""
    if char in "'\"":
        stack.append(["$'" if char == "'" and dollar else char, 0])
    elif context(stack) == "$(" and char in "()":
        stack[-1][1] += 1 if char == "(" else -1
        if stack[-1][1] == 0:
            stack.pop()
