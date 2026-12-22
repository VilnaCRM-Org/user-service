#!/usr/bin/env python3
"""Open or update the one issue that lists the findings of the weekly production-image scan.

Usage: image-findings-issue.py <log of `make image-scan`>

Reads GITHUB_REPOSITORY and RUN_URL, and calls the REST API with `gh`, which needs `issues: write`.
A log without a finding (a scan that failed to run, or a clean one) changes no issue. The open issue
of an earlier run is found by the marker in its body and updated, so there is never a second one.
"""
import json
import os
import pathlib
import re
import subprocess
import sys

MARKER = "<!-- image-scan-findings -->"
TITLE = "Weekly image scan: HIGH or CRITICAL findings in the production image"
# The summary line that Trivy prints for every scanned target that has findings.
FINDINGS = re.compile(r"^Total: [1-9]\d* \(", re.MULTILINE)
# The API refuses a body above 65536 characters.
LOG_LIMIT = 60000


def body(log, run_url):
    if len(log) > LOG_LIMIT:
        log = log[:LOG_LIMIT] + "\n... truncated, see the run"
    # A fence longer than any in the log keeps the log inside the code block.
    fence = "`" * max([4] + [len(run) + 1 for run in re.findall(r"`+", log)])
    return (
        f"{MARKER}\nThe scheduled `make image-scan` reported findings: {run_url}\n\n"
        "Update the base image or the dependency; an accepted finding goes to `.trivyignore`.\n\n"
        f"{fence}text\n{log}\n{fence}\n"
    )


def gh(args, payload=None):
    result = subprocess.run(
        ["gh", "api", *args, *(["--input", "-"] if payload else [])],
        input=json.dumps(payload) if payload else None,
        capture_output=True,
        text=True,
        check=True,
    )
    return result.stdout


def open_issue_number(repository):
    """The number of the open issue that an earlier run of the workflow created, or None."""
    pages = json.loads(
        gh(["--paginate", "--slurp", f"repos/{repository}/issues?state=open&creator=github-actions%5Bbot%5D&per_page=100"])
    )
    for issue in (issue for page in pages for issue in page):
        if "pull_request" not in issue and (issue.get("body") or "").startswith(MARKER):
            return issue["number"]
    return None


def main(argv):
    if len(argv) != 2:
        print("usage: image-findings-issue.py <log of make image-scan>", file=sys.stderr)
        return 2
    log = pathlib.Path(argv[1]).read_text(encoding="utf-8", errors="replace")
    if not FINDINGS.search(log):
        print("image-findings-issue: the log reports no finding; no issue is opened or changed")
        return 0
    repository = os.environ["GITHUB_REPOSITORY"]
    content = {"title": TITLE, "body": body(log, os.environ["RUN_URL"])}
    number = open_issue_number(repository)
    if number is None:
        gh(["--method", "POST", f"repos/{repository}/issues"], content)
        print("image-findings-issue: opened the issue")
    else:
        gh(["--method", "PATCH", f"repos/{repository}/issues/{number}"], content)
        print(f"image-findings-issue: updated issue #{number}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
