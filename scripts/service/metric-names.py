#!/usr/bin/env python3
"""Fail when a rule or a dashboard uses a `user_service_*` metric that the service does not export.

Usage: scripts/service/metric-names.py <metrics.rs> <rules or dashboard>...

The catalogue is crates/shared/domain/src/metrics.rs. Its histograms, the names inside `impl Histogram`, exist in
Prometheus only as the series `<name>_bucket`, `<name>_sum` and `<name>_count`: the bare name matches nothing, so a rule
that uses it would never fire, and no other metric has these series. Exit status: 0 every name is exported; 1 one is not,
or the catalogue holds no name.
"""
import re
import sys
from pathlib import Path

SERIES = ("_bucket", "_sum", "_count")
NAME = r"user_service_[a-z0-9_]+"


def exported(catalogue: str) -> set[str]:
    """The series that Prometheus holds for the metrics of the catalogue."""
    names = set(re.findall(f'"({NAME})"', catalogue))
    block = re.search(r"^impl Histogram \{$.*?^\}$", catalogue, re.MULTILINE | re.DOTALL)
    histograms = set(re.findall(f'"({NAME})"', block[0])) if block else set()
    return (names - histograms) | {name + series for name in histograms for series in SERIES}


def unknown(catalogue: str, text: str) -> list[str]:
    return sorted(set(re.findall(NAME, text)) - exported(catalogue))


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print("usage: metric-names.py <metrics.rs> <file>...", file=sys.stderr)
        return 1
    catalogue = Path(argv[0]).read_text(encoding="utf-8")
    if not exported(catalogue):
        print(f"metric-names: no metric name found in {argv[0]}", file=sys.stderr)
        return 1
    missing = [(path, name) for path in argv[1:] for name in unknown(catalogue, Path(path).read_text(encoding="utf-8"))]
    for path, name in missing:
        print(f"metric-names: {path}: {name} is not exported by the service", file=sys.stderr)
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
