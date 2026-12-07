"""Parses a static PHP config (`return [...];`) without executing it.

Only a whitelist grammar is accepted: the open tag, an optional
`declare(strict_types=1);`, plain `use` imports, then `return` with one array
literal and `;`. Array elements may only be plain strings, integers, `true`,
`false`, `null`, `Name::class` (resolved through the `use` imports, as PHP
does) and nested arrays, so no expression (ternary,
operator, call, variable, constant, interpolation) can change the value that
PHP returns from the value read here. A line comment stops before `?>` (PHP
leaves PHP mode there) and `#[` is an attribute, not a comment, so neither can
hide code from this parser: both are rejected.
"""

import re

TOKEN_PATTERN = re.compile(
    r"""
    (?P<space>\s+)
    | (?P<comment>(?://|\#(?!\[))(?:[^\n?]|\?(?!>))*|/\*.*?\*/)
    | (?P<open><\?php\b)
    | (?P<single>'(?:[^'\\]|\\.)*')
    | (?P<double>"[^"$\\]*")
    | (?P<int>0|[1-9][0-9]*)(?![\w.])
    | (?P<name>[A-Za-z_\\][\w\\]*)
    | (?P<punct>=>|::|[\[\](),;=])
    """,
    re.VERBOSE | re.DOTALL,
)
CONSTANTS = {"true": True, "false": False, "null": None}
INTEGER_KEY = re.compile(r"0|-?[1-9][0-9]*")
# 64-bit PHP: a literal past PHP_INT_MAX becomes a float and a numeric string
# key outside [PHP_INT_MIN, PHP_INT_MAX] stays a string, so both are rejected.
INT_MIN, INT_MAX = -(2**63), 2**63 - 1
# PHP's "no integer key yet" marker: the first positional key is then 0, and
# after integer key k the next positional key is max(next, k + 1).
NO_INT_KEY = INT_MIN - 1
DECLARE_TOKENS = (
    ("punct", "("),
    ("name", "strict_types"),
    ("punct", "="),
    ("int", "1"),
    ("punct", ")"),
    ("punct", ";"),
)


class PhpConfigError(ValueError):
    """The file is not a static array config."""


def _unescape_single(literal):
    return re.sub(r"\\([\\'])", r"\1", literal[1:-1])


def tokenize(text):
    """Returns [(kind, value)]; any character outside the grammar fails."""
    tokens, index = [], 0
    while index < len(text):
        match = TOKEN_PATTERN.match(text, index)
        if match is None:
            raise PhpConfigError(f"unsupported syntax at offset {index}")
        index = match.end()
        kind = match.lastgroup
        if kind in ("space", "comment"):
            continue
        value = match.group()
        if kind == "single":
            kind, value = "string", _unescape_single(value)
        elif kind == "double":
            kind, value = "string", value[1:-1]
        tokens.append((kind, value))
    return tokens


def checked_int(text):
    """A decimal integer within 64-bit PHP's integer range."""
    number = int(text)
    if not INT_MIN <= number <= INT_MAX:
        raise PhpConfigError(f"integer {text} is outside the PHP integer range")
    return number


def php_key(key):
    """The key PHP stores: a decimal integer string becomes that integer."""
    if isinstance(key, bool) or not isinstance(key, (str, int)):
        raise PhpConfigError(f"unsupported key {key!r}")
    if isinstance(key, str) and INTEGER_KEY.fullmatch(key):
        return checked_int(key)
    return key


class _Parser:
    def __init__(self, tokens):
        self.tokens = tokens
        self.index = 0
        self.imports = {}

    def peek(self, offset=0):
        position = self.index + offset
        return self.tokens[position] if position < len(self.tokens) else (None, None)

    def take(self, kind, value=None):
        token = self.peek()
        if token[0] != kind or (value is not None and token[1] != value):
            raise PhpConfigError(f"expected {value or kind}, found {token[1]!r}")
        self.index += 1
        return token[1]

    def accept(self, kind, value):
        if self.peek() == (kind, value):
            self.index += 1
            return True
        return False

    def preamble(self):
        self.take("open")
        if self.accept("name", "declare"):
            for kind, part in DECLARE_TOKENS:
                self.take(kind, part)
        while self.accept("name", "use"):
            target = self.take("name").lstrip("\\")
            alias = target.rsplit("\\", 1)[-1]
            if self.accept("name", "as"):
                alias = self.take("name")
            if alias.lower() in self.imports or "\\" in alias:
                raise PhpConfigError(f"unsupported import alias {alias!r}")
            self.imports[alias.lower()] = target
            self.take("punct", ";")

    def resolve_class(self, name):
        """Name::class as PHP resolves it in a file without a namespace."""
        if name.startswith("\\"):
            return name[1:]
        first, _, rest = name.partition("\\")
        if first.lower() in ("self", "static", "parent"):
            raise PhpConfigError(f"unsupported class reference {name!r}")
        target = self.imports.get(first.lower(), first)
        return f"{target}\\{rest}" if rest else target

    def value(self):
        kind, value = self.peek()
        if (kind, value) == ("punct", "["):
            return self.array()
        self.index += 1
        if kind == "string":
            return value
        if kind == "int":
            return checked_int(value)
        if kind == "name" and value.lower() in CONSTANTS:
            return CONSTANTS[value.lower()]
        if kind == "name" and self.accept("punct", "::"):
            self.take("name", "class")
            return self.resolve_class(value)
        raise PhpConfigError(f"unsupported value {value!r}")

    def element(self, result, state):
        first = self.value()
        if not self.accept("punct", "=>"):
            positional = {NO_INT_KEY: 0}.get(state["next"], state["next"])
            key, value = checked_int(positional), first
        else:
            key, value = php_key(first), self.value()
        if key in result:
            raise PhpConfigError(f"duplicate key {key!r}")
        if isinstance(key, int):
            # PHP numbers the next positional element after the largest int key.
            state["next"] = max(state["next"], key + 1)
        result[key] = value

    def array(self):
        self.take("punct", "[")
        result, state = {}, {"next": NO_INT_KEY}
        while not self.accept("punct", "]"):
            self.element(result, state)
            if not self.accept("punct", ","):
                self.take("punct", "]")
                break
        return result

    def document(self):
        self.preamble()
        self.take("name", "return")
        config = self.array()
        self.take("punct", ";")
        if self.peek() != (None, None):
            raise PhpConfigError("nothing may follow the returned array")
        return config


def parse_config(text):
    """The returned array as a dict; raises PhpConfigError on anything else."""
    return _Parser(tokenize(text)).document()
