"""Case registry: one place holds the metadata (documented in test-cases.md) and the executable check of each case."""

from dataclasses import dataclass, field
from typing import Callable

CASES = []
AREAS = {}  # prefix -> area title


@dataclass
class Case:
    id: str
    title: str
    area: str
    type: str  # positive negative edge security concurrency resilience contract
    prio: str
    pre: str
    steps: str
    expected: str
    fn: Callable
    tags: tuple = ()
    serial: bool = False
    result: str = "NOT RUN"  # PASS FAIL ERROR BLOCKED KNOWN-FAIL
    detail: str = ""
    seconds: float = 0.0


def case(id, title, area, type="negative", prio="P2", pre="A registered, confirmed user with a valid session.", steps="", expected="", tags=(), serial=False):
    def deco(fn):
        if any(c.id == id for c in CASES):
            raise ValueError(f"duplicate case id {id}")
        CASES.append(Case(id, title, area, type, prio, pre, steps, expected, fn, tuple(tags), serial))
        return fn
    return deco


def matrix(prefix, area, rows, build, type="negative", prio="P2", pre="None.", tags=()):
    """Generate one case per row. rows: (suffix, title, params...) ; build(params) returns (steps, expected, fn)."""
    for i, row in enumerate(rows, 1):
        title, rest = row[0], row[1:]
        steps, expected, fn = build(*rest)
        case(f"{prefix}-{i:03d}", title, area, type, prio, pre, steps, expected, tags)(fn)
