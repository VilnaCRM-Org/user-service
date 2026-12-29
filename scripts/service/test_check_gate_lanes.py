#!/usr/bin/env python3
"""Negative tests of the CI lanes of check-gate-lanes.py: each change to a copy of the repository must fail it."""
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/service/check-gate-lanes.py"
COPIED = ("Makefile", ".github/workflows", ".github/openapi-spec", "deploy/chart", "deploy/routes", "tests/deployed-smoke")
TESTS = ".github/workflows/tests.yml"
SCHEDULED = ".github/workflows/scheduled.yml"
E2E = r"^( +)- run: make e2e-tests$"
CASES = (
    ("an ignored exit status", TESTS, E2E, r"\1- run: make e2e-tests || true"),
    ("a removed step", TESTS, E2E, r"\1- run: echo"),
    ("a step that may fail", TESTS, E2E, r"\1- run: make e2e-tests\n\1  continue-on-error: true"),
    ("a step that is switched off", TESTS, E2E, r"\1- run: make e2e-tests\n\1  if: false"),
    ("a dry run", TESTS, E2E, r"\1- run: make -n e2e-tests"),
    ("a path filter", TESTS, r"^  pull_request:\n", "  pull_request:\n    paths: [docs/**]\n"),
    ("a lane removed from the list", "tests/deployed-smoke/lanes.txt", r"^ci tests.yml:e2e-tests\n", ""),
    (
        "an image scan that a draft skips",
        TESTS,
        r"(name: Production-image scan\n    needs: changes\n    if: .*)$",
        r"\1 && !github.event.pull_request.draft",
    ),
    (
        "end-to-end tests that a draft skips",
        TESTS,
        r"(name: End-to-end tests\n    needs: changes\n    if: .*)$",
        r"\1 && !github.event.pull_request.draft",
    ),
    ("a nightly suite that does not run", SCHEDULED, r"^( +)make bats BATS_ARGS=.*$", r"\1echo"),
    ("a mutation shard that is switched off", SCHEDULED, r"count != '0'", "count == '0'"),
    ("a route file that the chart does not carry", "deploy/routes/user-service.json", r'"anonymous": false', '"anonymous": true'),
    ("a target removed from make ci", "Makefile", r"^(CI_TESTS_TARGETS :=.*) e2e-tests", r"\1"),
)


def run(tree):
    command = [sys.executable, str(SCRIPT), "--root", str(tree)]
    return subprocess.run(command, capture_output=True, text=True, check=False)


def copy(tree):
    for name in COPIED:
        source, target = ROOT / name, tree / name
        target.parent.mkdir(parents=True, exist_ok=True)
        if source.is_dir():
            shutil.copytree(source, target)
        else:
            shutil.copyfile(source, target)


def main():
    failures = []
    for label, path, pattern, replacement in (("the unchanged copy", None, None, None),) + CASES:
        with tempfile.TemporaryDirectory() as scratch:
            tree = Path(scratch)
            copy(tree)
            if path is not None:
                text = (tree / path).read_text()
                changed = re.sub(pattern, replacement, text, count=1, flags=re.MULTILINE)
                if changed == text:
                    failures.append(f"{label}: the change did not apply")
                    continue
                (tree / path).write_text(changed)
            expected = 0 if path is None else 1
            status = run(tree).returncode
            if status != expected:
                failures.append(f"{label}: exit status {status}, expected {expected}")
    for failure in failures:
        print(f"test_check_gate_lanes: {failure}", file=sys.stderr)
    if not failures:
        print(f"test_check_gate_lanes: all {len(CASES)} changes are refused")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
