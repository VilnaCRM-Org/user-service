#!/usr/bin/env python3
"""The memory gate of publish.yml (S14.13): a recent soak on main stayed within its budgets.

Usage: soak-check.py --repo <owner/name> [--max-age-days 14]

The newest finished run of soak.yml on main that ran every scenario of tests/Load/soak decides. A run with a part of the
scenarios proves nothing about the others, so it is passed over, unless one of its scenarios failed: a failure always
counts, also while the failed run is started again. A run of a commit that is not on main (a tag may be called main too)
never counts. A red, cancelled or old run, and an answer that cannot be read, stop the publish, so an image never reaches the
cluster after a soak that found memory above its budget. The way out is a green run: `gh workflow run soak.yml`.

Exit status: 0 the soak is green and recent; 1 it is not; 2 usage error or an answer that cannot be read.
"""
import argparse
import datetime
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
# restartUnderLoad has a workflow job and a target of its own.
NOT_SOAKED = {"restartUnderLoad"}
WORKFLOW = "soak.yml"
RUNS_READ = 20


def output_of(*command):
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def scenarios(root=ROOT):
    return {path.stem for path in (root / "tests/Load/soak").glob("*.js")} - NOT_SOAKED


def job_results(repo, run_id, run=output_of):
    """The conclusion of each scenario of a run; its jobs are named `Soak <scenario>`."""
    answer = json.loads(run("gh", "api", f"repos/{repo}/actions/runs/{run_id}/jobs?filter=latest&per_page=100"))
    names = ((job["name"].split(" "), job["conclusion"]) for job in answer["jobs"])
    return {words[1]: conclusion for words, conclusion in names if len(words) == 2 and words[0] == "Soak"}


def head_of_main(repo, run=output_of):
    """The commit of the branch: a comparison with the name `main` could mean a tag."""
    return json.loads(run("gh", "api", f"repos/{repo}/git/ref/heads/main"))["object"]["sha"]


def on_main(repo, head, sha, run=output_of):
    answer = json.loads(run("gh", "api", f"repos/{repo}/compare/{head}...{sha}?per_page=1"))
    return answer["status"] in ("identical", "behind")


def problem(repo, wanted, now, max_age, run=output_of):
    """Why nothing may be published, or None."""
    query = f"repos/{repo}/actions/workflows/{WORKFLOW}/runs?branch=main&per_page={RUNS_READ}"
    runs = [
        row
        for row in json.loads(run("gh", "api", query))["workflow_runs"]
        if row["event"] in ("schedule", "workflow_dispatch") and row["head_branch"] == "main"
    ]
    head = head_of_main(repo, run)
    for row in sorted(runs, key=lambda entry: entry["created_at"], reverse=True):
        if not on_main(repo, head, row["head_sha"], run):
            continue
        results = job_results(repo, row["id"], run)
        if row["status"] != "completed":
            # A first attempt decides nothing yet unless a scenario failed already; a later one repeats a run that
            # somebody did not accept.
            if row["run_attempt"] > 1:
                return f"the soak {row['html_url']} is being repeated"
            if "failure" in results.values():
                return f"the soak {row['html_url']} still runs, and a scenario failed"
            continue
        failed = sorted(name for name, conclusion in results.items() if conclusion != "success")
        if failed or row["conclusion"] != "success":
            return f"the soak {row['html_url']} did not pass ({', '.join(failed) or row['conclusion']})"
        if wanted - set(results):
            continue
        age = now - datetime.datetime.fromisoformat(row["created_at"])
        if age > max_age:
            return f"the last full soak {row['html_url']} is {age.days} days old (at most {max_age.days})"
        print(f"the soak {row['html_url']} of {row['head_sha']} stayed within its budgets")
        return None
    return "no finished run of soak.yml on main ran every scenario"


def main(argv, run=output_of, now=None):
    parser = argparse.ArgumentParser(description="Verify that a recent soak stayed within its memory budgets.")
    parser.add_argument("--repo", required=True)
    parser.add_argument("--max-age-days", type=int, default=14)
    args = parser.parse_args(argv)
    now = now or datetime.datetime.now(datetime.timezone.utc)
    wanted = scenarios()
    try:
        if not wanted:
            raise ValueError("tests/Load/soak holds no scenario")
        found = problem(args.repo, wanted, now, datetime.timedelta(days=args.max_age_days), run)
    except (subprocess.CalledProcessError, ValueError, KeyError, TypeError) as error:
        detail = getattr(error, "stderr", "") or error
        print(f"::error::The soak could not be read: {str(detail).strip()}")
        return 2
    if found:
        print(f"::error::{found}; run it with `gh workflow run soak.yml` and publish again when it is green")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
