#!/usr/bin/env python3
"""Open or update the one issue that says the weekly production-image scan has findings.

Usage: image-findings-issue.py detect <log of `make image-scan`>
       image-findings-issue.py report

`detect` prints `findings=true` or `findings=false`, the job output that decides whether `report` runs;
a scan that failed to run has no finding. `report` reads GITHUB_REPOSITORY and RUN_URL, never the log,
and calls the REST API with `gh`, which needs `issues: write`. The repository is public, so the issue
holds no vulnerability id, package name, count or log text. The open issue of an earlier run is found
by the marker in its body and updated, so there is never a second one.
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


def body(run_url):
    return (
        f"{MARKER}\nThe weekly image scan reported HIGH or CRITICAL findings: {run_url}\n\n"
        "To handle them, run `make image-scan` locally, then update the base image or the dependency; "
        "an accepted finding goes to `.trivyignore`. Do not copy the details of a finding into this issue.\n"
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


def report():
    repository = os.environ["GITHUB_REPOSITORY"]
    content = {"title": TITLE, "body": body(os.environ["RUN_URL"])}
    number = open_issue_number(repository)
    if number is None:
        gh(["--method", "POST", f"repos/{repository}/issues"], content)
        print("image-findings-issue: opened the issue")
    else:
        gh(["--method", "PATCH", f"repos/{repository}/issues/{number}"], content)
        print(f"image-findings-issue: updated issue #{number}")


def main(argv):
    if len(argv) == 3 and argv[1] == "detect":
        log = pathlib.Path(argv[2]).read_text(encoding="utf-8", errors="replace")
        print(f"findings={'true' if FINDINGS.search(log) else 'false'}")
        return 0
    if argv[1:] == ["report"]:
        report()
        return 0
    print("usage: image-findings-issue.py detect <log of make image-scan> | report", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
