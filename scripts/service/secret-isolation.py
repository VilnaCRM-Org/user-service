#!/usr/bin/env python3
"""Static secret-isolation check of the workflows (story 16.4).

A pull request may come from a branch that edits the workflow, so nothing that a pull-request job runs may hold
anything worth stealing. For every workflow that a pull request starts (`pull_request`, `pull_request_target`):

  1. the workflow declares `permissions:` and neither it nor a job grants `write` or `write-all`. One exception:
     a job whose only write scope is `security-events` and that has a `github/codeql-action/analyze` or
     `github/codeql-action/upload-sarif` step may keep it, with `contents: read` and `actions: read` as its other
     scopes. It uploads SARIF findings to code scanning; it holds no secret, no Environment and no persisted
     credential (rules 2 to 4 still apply to it) and cannot change the repository content;
  2. no job reads a secret (`secrets.X`, `secrets: inherit`); `secrets.GITHUB_TOKEN` is the read-only token;
  3. every `actions/checkout` step sets `persist-credentials: false`, and none sets it to true;
  4. no job names an `environment:` (an Environment holds secrets and protection rules for main only).

For every workflow, whatever starts it:

  5. a job that reads a secret other than `GITHUB_TOKEN`, or checks out with `persist-credentials: true`, runs in
     an Environment (`environment:`) and keeps the condition `github.ref == 'refs/heads/main'` as defence in depth.
     The Environment must allow only the main branch (docs/repository-settings.md): a branch can edit the `if:`
     of its own copy of the workflow, but it cannot pass the deployment-branch rule of the Environment.
     One exception: GitHub refuses `environment:` in a job that calls a workflow. A job may leave it out when it calls
     a workflow of CALLED_WORKFLOWS, pinned to a full commit SHA, whose own job enters the Environment. It names each
     secret (`secrets: inherit` stays refused), has no steps, and keeps the `main` condition.

Usage: secret-isolation.py [--root DIR]    (default: the current directory, .github/workflows/*.yml and *.yaml)
Exit status: 0 clean, 1 violations (one line `file: reason` each), 2 usage error or unreadable workflow.
"""
import json
import pathlib
import re
import sys

try:
    import yaml
except ImportError:  # pragma: no cover - the CI image and the development image ship PyYAML
    print("secret-isolation: python3 needs PyYAML (apt-get install python3-yaml)", file=sys.stderr)
    sys.exit(2)

PULL_REQUEST_EVENTS = ("pull_request", "pull_request_target")
SECRET_REFERENCE = re.compile(r"secrets\s*\.\s*(?!GITHUB_TOKEN\b)\w+|secrets\s*\[", re.IGNORECASE)
MAIN_GUARD = "refs/heads/main"
# The workflows of bootstrap-infrastructure that enter the Environment themselves.
CALLED_WORKFLOWS = ("service-publish.yml",)
LISTED_CALL = re.compile(r"VilnaCRM-Org/bootstrap-infrastructure/\.github/workflows/(?:"
                         + "|".join(re.escape(name) for name in CALLED_WORKFLOWS) + r")@[0-9a-f]{40}")
NAMED_SECRET = re.compile(r"\$\{\{ *secrets\.\w+ *\}\}")


def events_of(workflow):
    # YAML 1.1 reads the key `on` as the boolean True.
    on = workflow.get("on", workflow.get(True))
    if isinstance(on, str):
        return {on}
    if isinstance(on, list):
        return set(on)
    if isinstance(on, dict):
        return set(on)
    return set()


def writes(permissions):
    if permissions in ("write-all",):
        return ["write-all"]
    if isinstance(permissions, dict):
        return [scope for scope, level in permissions.items() if str(level).lower() == "write"]
    return []


def reads_secret(node):
    text = json.dumps(node, default=str)
    return bool(SECRET_REFERENCE.search(text)) or (isinstance(node, dict) and "secrets" in node)


def checkout_steps(job):
    for step in job.get("steps") or []:
        if isinstance(step, dict) and str(step.get("uses", "")).startswith("actions/checkout@"):
            yield step


SARIF_ACTIONS = ("github/codeql-action/analyze@", "github/codeql-action/upload-sarif@")
SARIF_UPLOAD_SCOPES = {"security-events", "contents", "actions"}


def is_sarif_upload_job(job):
    """True for a job that only uploads SARIF: security-events is its one write scope, and its other scopes are
    contents and actions (read), with a CodeQL analyze or upload-sarif step."""
    permissions = job.get("permissions")
    if not isinstance(permissions, dict) or set(permissions) - SARIF_UPLOAD_SCOPES:
        return False
    if writes(permissions) != ["security-events"]:
        return False
    return any(str(step.get("uses", "")).startswith(SARIF_ACTIONS) for step in job.get("steps") or [] if isinstance(step, dict))


def persist_value(step):
    return str((step.get("with") or {}).get("persist-credentials", "")).lower()


def is_listed_call(job):
    """True for a job that only calls a listed, pinned workflow and names every secret that it passes."""
    secrets = job.get("secrets")
    if not isinstance(secrets, dict) or not all(NAMED_SECRET.fullmatch(str(value)) for value in secrets.values()):
        return False
    rest = {key: value for key, value in job.items() if key != "secrets"}
    return bool(LISTED_CALL.fullmatch(str(job.get("uses", "")))) and not {"steps", "runs-on"} & set(job) and not reads_secret(rest)


def check_workflow(name, workflow, out):
    pull_requests = bool(events_of(workflow) & set(PULL_REQUEST_EVENTS))
    jobs = workflow.get("jobs") or {}
    if pull_requests and "permissions" not in workflow:
        out(f"{name}: a pull-request workflow declares no top-level permissions, so the token default applies")
    if pull_requests:
        for scope in writes(workflow.get("permissions")):
            out(f"{name}: the workflow grants {scope}: write to a pull-request job")
        if reads_secret(workflow.get("env") or {}):
            out(f"{name}: the workflow env reads a secret")
    for job_id, job in jobs.items():
        job = job or {}
        where = f"{name}: job {job_id}"
        secret = reads_secret(job)
        persisted = any(persist_value(step) == "true" for step in checkout_steps(job))
        if pull_requests:
            granted = [] if is_sarif_upload_job(job) else writes(job.get("permissions"))
            for scope in granted:
                out(f"{where} grants {scope}: write in a pull-request workflow")
            if secret:
                out(f"{where} reads a secret in a pull-request workflow")
            if "environment" in job:
                out(f"{where} names an environment in a pull-request workflow")
            for step in checkout_steps(job):
                if persist_value(step) != "false":
                    out(f"{where} checks out without persist-credentials: false in a pull-request workflow")
        if secret or persisted:
            if "environment" not in job and not is_listed_call(job):
                out(f"{where} holds a secret or persisted credentials and runs in no environment")
            if MAIN_GUARD not in str(job.get("if", "")):
                out(f"{where} holds a secret or persisted credentials and has no {MAIN_GUARD} condition")


def main(argv):
    root = pathlib.Path(".")
    args = list(argv)
    if args[:1] == ["--root"] and len(args) > 1:
        root = pathlib.Path(args[1])
        args = args[2:]
    if args:
        print("usage: secret-isolation.py [--root DIR]", file=sys.stderr)
        return 2
    workflows = sorted(path for path in (root / ".github" / "workflows").glob("*.*") if path.suffix in (".yml", ".yaml"))
    if not workflows:
        print("secret-isolation: no workflow under .github/workflows", file=sys.stderr)
        return 2
    found = []
    for path in workflows:
        try:
            workflow = yaml.safe_load(path.read_text(encoding="utf-8"))
        except (OSError, yaml.YAMLError) as error:
            print(f"secret-isolation: {path}: {error}", file=sys.stderr)
            return 2
        if not isinstance(workflow, dict):
            print(f"secret-isolation: {path}: not a workflow mapping", file=sys.stderr)
            return 2
        check_workflow(path.name, workflow, found.append)
    for line in found:
        print(line)
    if found:
        print(f"secret-isolation: {len(found)} violation(s)", file=sys.stderr)
        return 1
    print(f"secret-isolation: ok ({len(workflows)} workflows)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
