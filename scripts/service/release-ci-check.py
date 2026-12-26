#!/usr/bin/env python3
"""The publish precondition of release-image.yml and publish.yml: CI passed on the released commit.

Usage: release-ci-check.py --repo <owner/name> (--tag <vX.Y.Z> | --commit <sha>) [--timeout <seconds>]
                             [--interval <seconds>] [--defer]

With --commit the checks of exactly that commit of main count. With --tag:

The commit of a release tag made by release.yml is `chore(release): vX.Y.Z [skip ci]`, on which no workflow runs.
When the tagged commit is exactly that (one parent; only CHANGELOG.md, Cargo.toml and Cargo.lock changed; in the
last two only the version lines of the workspace, to X.Y.Z), the checks of its parent are verified; otherwise those
of the tagged commit. Every check of REQUIRED has to be `completed` with the conclusion `success`, reported by
GitHub Actions for a push run on main. A failed, cancelled or skipped check ends the run at once; a missing or
pending one, and an API call that fails, is waited for and ends it when the time runs out. With --defer that last
case exits 0 and leaves the decision to a later run without it. Nothing else passes.

On success the SHA of the tagged commit is printed and, in a workflow, written to the step output `sha`.
Exit status: 0 verified (or deferred); 1 not verified; 2 usage error or a repository that cannot be read.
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


def only_the_version_changed(before, after, version):
    """Whether `after` is `before` with version lines of the workspace's own packages set to `version`.

    In Cargo.toml that is the line of [workspace.package]; in Cargo.lock a package without a `source`."""
    old, new = before.split("\n"), after.split("\n")
    if len(old) != len(new):
        return False
    wanted = f'version = "{version}"'
    for index, (was, now) in enumerate(zip(old, new)):
        if was == now:
            continue
        if now != wanted or not was.startswith('version = "'):
            return False
        above = old[:index]
        header = next((line for line in reversed(above) if line.startswith("[")), "")
        block = old[index:]
        block = block[: block.index("")] if "" in block else block
        workspace_table = header == "[workspace.package]"
        own_package = header == "[[package]]" and not any(line.startswith("source = ") for line in block)
        if not (workspace_table or own_package):
            return False
    return True


def commit_to_verify(tag, run=output_of):
    """(SHA of the tagged commit, SHA of the commit whose checks count)."""
    tagged = run("git", "rev-parse", "--verify", f"refs/tags/{tag}^{{commit}}").strip()
    parents = run("git", "rev-list", "--parents", "-n", "1", tagged).split()[1:]
    subject = run("git", "log", "-1", "--format=%s", tagged).strip()
    if subject != f"chore(release): {tag} [skip ci]" or len(parents) != 1:
        return tagged, tagged
    names = run("git", "diff", "--name-only", "-z", "--no-renames", parents[0], tagged)
    changed = {name for name in names.split("\0") if name}
    if not changed <= RELEASE_FILES:
        return tagged, tagged
    for path in sorted(changed - {"CHANGELOG.md"}):
        before, after = (run("git", "show", f"{commit}:{path}") for commit in (parents[0], tagged))
        if not only_the_version_changed(before, after, tag.removeprefix("v")):
            return tagged, tagged
    return tagged, parents[0]


def pages(repo, path, key, run=output_of):
    """The rows under `key` of every page of `repos/<repo>/<path>`."""
    rows = []
    page = 1
    while True:
        answer = json.loads(run("gh", "api", f"repos/{repo}/{path}&per_page={PAGE_SIZE}&page={page}"))
        rows.extend(answer[key])
        if len(answer[key]) < PAGE_SIZE:
            return rows
        page += 1


def check_runs(repo, sha, run=output_of):
    """Every latest check run of the commit that belongs to a push run on main."""
    query = f"actions/runs?head_sha={sha}&branch=main&event=push"
    suites = {row["check_suite_id"] for row in pages(repo, query, "workflow_runs", run)}
    runs = pages(repo, f"commits/{sha}/check-runs?filter=latest", "check_runs", run)
    return [r for r in runs if r["check_suite"]["id"] in suites]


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
    """True when every required check succeeded, False when one did not succeed, None when `timeout` seconds
    passed without either."""
    deadline = clock() + timeout
    while True:
        try:
            failed, waiting = evaluate(fetch())
        except (subprocess.CalledProcessError, ValueError, KeyError, TypeError) as error:
            detail = getattr(error, "stderr", "") or error
            failed, waiting = [], [f"the checks could not be read: {str(detail).strip()}"]
        if failed:
            print(f"::error::CI did not pass: {'; '.join(failed)}")
            return False
        if not waiting:
            return True
        if clock() >= deadline:
            print(f"::warning::CI has no result after {timeout} seconds: {'; '.join(waiting)}")
            return None
        print(f"waiting for {len(waiting)} item(s), first: {waiting[0]}", flush=True)
        sleep(interval)


def main(argv):
    parser = argparse.ArgumentParser(description="Verify that CI passed on the commit of a release.")
    parser.add_argument("--repo", required=True)
    released = parser.add_mutually_exclusive_group(required=True)
    released.add_argument("--tag")
    released.add_argument("--commit")
    parser.add_argument("--timeout", type=int, default=2400)
    parser.add_argument("--interval", type=int, default=60)
    parser.add_argument("--defer", action="store_true")
    args = parser.parse_args(argv)
    if args.tag is not None and not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", args.tag):
        print(f"::error::The tag must be vX.Y.Z, got: {args.tag!r}")
        return 2
    if args.commit is not None and not re.fullmatch(r"[0-9a-f]{40}", args.commit):
        print(f"::error::The commit must be a full SHA, got: {args.commit!r}")
        return 2
    try:
        tagged, verified = commit_to_verify(args.tag) if args.tag else (args.commit, args.commit)
        print(f"{args.tag or args.commit} is {tagged}; the checks of {verified} count")
        passed = wait_for_checks(lambda: check_runs(args.repo, verified), args.timeout, args.interval)
    except (subprocess.CalledProcessError, ValueError, KeyError, TypeError) as error:
        detail = getattr(error, "stderr", "") or error
        print(f"::error::CI could not be verified: {detail}")
        return 2
    if passed is None and args.defer:
        print("no result yet; the next job waits on")
        return 0
    if passed is None:
        print("::error::CI did not report in time; nothing is published")
    if not passed:
        return 1
    if args.defer:
        return 0
    print(f"every required check passed on {verified}")
    step_output = os.environ.get("GITHUB_OUTPUT")
    if step_output:
        with open(step_output, "a", encoding="utf-8") as stream:
            stream.write(f"sha={tagged}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
