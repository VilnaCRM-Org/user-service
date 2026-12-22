#!/usr/bin/env python3
"""The publish precondition of release-image.yml: CI passed on the released commit.

Usage: release-ci-check.py --repo <owner/name> --tag <vX.Y.Z> [--timeout <seconds>] [--interval <seconds>]

The commit of a release tag made by release.yml is `chore(release): vX.Y.Z [skip ci]`, on which no workflow runs.
When the tagged commit is exactly that (one parent, only CHANGELOG.md, Cargo.toml and Cargo.lock changed), the
checks of its parent are verified; otherwise those of the tagged commit. Every check of REQUIRED has to be
`completed` with the conclusion `success`, reported by GitHub Actions. A failed, cancelled or skipped check ends
the run at once; a missing or pending one is waited for and ends it when the time runs out. Nothing else passes.

On success the SHA of the tagged commit is printed and, in a workflow, written to the step output `sha`.
Exit status: 0 verified; 1 not verified; 2 usage error or a call that could not run.
"""

import argparse
import json
import os
import re
import subprocess
import sys
import time

# The checks that docs/repository-settings.md marks "Required", without the two that only a pull request runs
# (`Pull-request title` and `Dependency review`). CodeQL and the findings upload are publications, not gates, and
# are not listed there as required. test_release_ci_check.py fails when this list and that document differ.
REQUIRED = (
    "Changes (Quality)",
    "Formatting check",
    "Static analysis",
    "Complexity limits",
    "Architecture boundaries",
    "Manifest and lock validation",
    "Crate isolation",
    "Persistence query metadata",
    "Configuration check",
    "Dependency policy",
    "Unused dependencies",
    "Changes (Tests)",
    "Tests and coverage",
    "End-to-end tests",
    "Production image build",
    "Fixtures image build",
    "Production-image scan",
    "Schemathesis",
    "Smoke load tests",
    "Changes (Contracts)",
    "Contract snapshots",
    "OpenAPI lint",
    "Changes (Change control)",
    "Protected configuration",
    "OpenAPI breaking changes",
    "GraphQL breaking changes",
    "Changes (Load tests)",
    "Load-script lint",
    "Changes (Security)",
    "Secrets scan",
    "Changes (Repository)",
    "Repository lint",
    "Repository invariants",
    "Documentation drift",
    "Architecture model",
    "Changes (Service)",
    "Service checks",
    "Advisory audit",
)

RELEASE_FILES = frozenset({"CHANGELOG.md", "Cargo.toml", "Cargo.lock"})
PAGE_SIZE = 100


def output_of(*command):
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def commit_to_verify(tag, run=output_of):
    """(SHA of the tagged commit, SHA of the commit whose checks count)."""
    tagged = run("git", "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}").strip()
    parents = run("git", "rev-list", "--parents", "-n", "1", tagged).split()[1:]
    subject = run("git", "log", "-1", "--format=%s", tagged).strip()
    if subject != f"chore(release): {tag} [skip ci]" or len(parents) != 1:
        return tagged, tagged
    changed = set(run("git", "diff", "--name-only", "--no-renames", parents[0], tagged).split())
    if not changed <= RELEASE_FILES:
        return tagged, tagged
    return tagged, parents[0]


def check_runs(repo, sha, run=output_of):
    """Every latest check run of the commit; the pages are read one by one."""
    runs = []
    page = 1
    while True:
        answer = json.loads(
            run("gh", "api", f"repos/{repo}/commits/{sha}/check-runs?filter=latest&per_page={PAGE_SIZE}&page={page}")
        )
        runs.extend(answer["check_runs"])
        if len(answer["check_runs"]) < PAGE_SIZE:
            return runs
        page += 1


def evaluate(runs):
    """(failed, waiting): the required checks that did not succeed, and those that have no result yet."""
    failed, waiting = [], []
    for name in REQUIRED:
        named = [r for r in runs if r["name"] == name and r["app"]["slug"] == "github-actions"]
        bad = sorted({r["conclusion"] for r in named if r["status"] == "completed" and r["conclusion"] != "success"})
        if bad:
            failed.append(f"{name} ({', '.join(str(c) for c in bad)})")
        elif not named:
            waiting.append(f"{name} (missing)")
        elif any(r["status"] != "completed" for r in named):
            waiting.append(f"{name} (pending)")
    return failed, waiting


def wait_for_checks(fetch, timeout, interval, clock=time.monotonic, sleep=time.sleep):
    """True when every required check succeeded within `timeout` seconds."""
    deadline = clock() + timeout
    while True:
        failed, waiting = evaluate(fetch())
        if failed:
            print(f"::error::CI did not pass: {'; '.join(failed)}")
            return False
        if not waiting:
            return True
        if clock() >= deadline:
            print(f"::error::CI has no result after {timeout} seconds: {'; '.join(waiting)}")
            return False
        print(f"waiting for {len(waiting)} check(s), first: {waiting[0]}", flush=True)
        sleep(interval)


def main(argv):
    parser = argparse.ArgumentParser(description="Verify that CI passed on the commit of a release tag.")
    parser.add_argument("--repo", required=True)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--timeout", type=int, default=2400)
    parser.add_argument("--interval", type=int, default=60)
    args = parser.parse_args(argv)
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", args.tag):
        print(f"::error::The tag must be vX.Y.Z, got: {args.tag!r}")
        return 2
    try:
        tagged, verified = commit_to_verify(args.tag)
        print(f"{args.tag} is {tagged}; the checks of {verified} count")
        passed = wait_for_checks(lambda: check_runs(args.repo, verified), args.timeout, args.interval)
    except (subprocess.CalledProcessError, ValueError, KeyError, TypeError) as error:
        detail = getattr(error, "stderr", "") or error
        print(f"::error::CI could not be verified: {detail}")
        return 2
    if not passed:
        return 1
    print(f"every required check passed on {verified}")
    step_output = os.environ.get("GITHUB_OUTPUT")
    if step_output:
        with open(step_output, "a", encoding="utf-8") as stream:
            stream.write(f"sha={tagged}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
