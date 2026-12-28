#!/usr/bin/env python3
"""Check the lanes of the post-deploy gate (story 15.7) and the test lanes of CI: `make check-gate-lanes`.

The lanes are listed in tests/deployed-smoke/lanes.txt, one `<kind> <name>` per line, kind `gate` (a PostSync Job of a
TEST deploy), `analysis` (an AnalysisTemplate of the production canary) or `ci` (`<workflow>:<make target>`, a test lane
of .github/workflows). The check fails when

  * a required lane (smoke, schemathesis, k6-smoke, canary-smoke) is missing from the list: a lane was removed;
  * a listed lane has no definition in the chart (`# lane: <name>` in gate-jobs.yaml.txt or analysis.yaml.txt), no entry
    under `gate.lanes` of values.yaml or no deadline, or is switched off in values-test.yaml;
  * the chart defines a lane that the list does not name: an undeclared Job;
  * the effective canary steps of values-prod.yaml run no `canary-smoke` analysis, or the TEST values leave the gate off;
  * the copy of the smoke scripts, of the OpenAPI snapshot or of the route file under the chart's files/ differs from its source (a chart
    cannot read outside its directory); `--sync` refreshes the copies;
  * a required CI lane is missing from the list, or a listed one is removed or loosened: its workflow lost its trigger
    (or gained a path filter), no step runs `make <target>` with its exit status kept, the job or the step may fail
    without failing the run (`continue-on-error`) or runs under another condition than the change detection, or the
    Makefile no longer lists the target in `make ci` (lanes of a pull request).

The CI lanes are checked in a tree that holds a Makefile or .github/workflows: a copy of the chart alone has neither.

Usage: check-gate-lanes.py [--root DIR] [--sync]     Exit status: 0 clean, 1 violations, 2 usage error.
"""
import argparse
import re
import shutil
import sys
from pathlib import Path

import yaml

REQUIRED = {("gate", "smoke"), ("gate", "schemathesis"), ("gate", "k6-smoke"), ("analysis", "canary-smoke")}
CHART = Path("deploy/chart")
LANES = Path("tests/deployed-smoke/lanes.txt")
SCRIPTS = Path("tests/deployed-smoke")
SPEC = Path(".github/openapi-spec/spec.yaml")
ROUTES = Path("deploy/routes/user-service.json")
WORKFLOWS = Path(".github/workflows")
# The test lanes that must stay listed, per workflow, with the event that has to start it.
CI_LANES = {
    "tests.yml": (
        "pull_request",
        ("tests-with-coverage", "doc-tests", "e2e-tests", "image-scan", "schemathesis-validate", "smoke-load-tests"),
    ),
    "quality.yml": ("pull_request", ("service-checks", "validate-contract-snapshots")),
    "repository.yml": ("pull_request", ("lint-load-tests", "validate-openapi-spec")),
    "change-control.yml": ("pull_request", ("openapi-diff", "graphql-diff")),
    "scheduled.yml": ("schedule", ("integration-tests-pooler", "restart-load-test", "mutation-tests", "bats")),
}
CHANGED = "needs.changes.outputs.code == 'true'"
PUSHED = "(github.event_name == 'pull_request' || github.event.before != '0000000000000000000000000000000000000000')"
# In a job with several gates a step also runs after another one failed.
RUNS_ON = "!cancelled()"
CONDITIONS = {"", CHANGED, RUNS_ON}
# Conditions that only the named lane may have, because each of them can leave a lane out: the contract diffs ask a step
# of their own job for the change detection; `schemathesis` and the aggregator of the smoke shards run also after a
# failed need and fail on a draft; the scheduled lanes belong to the weekly or the nightly start of their workflow.
DIFF = f"{RUNS_ON} && steps.detect.outputs.code == 'true' && {PUSHED}"
WEEKLY = "github.event.schedule != '30 22 * * *'"
NIGHTLY = "needs.nightly-plan.outputs.bats == 'true'"
LANE_CONDITIONS = {
    "change-control.yml:openapi-diff": {DIFF},
    "change-control.yml:graphql-diff": {DIFF},
    "tests.yml:schemathesis-validate": {f"{RUNS_ON} && {CHANGED}"},
    "tests.yml:smoke-load-tests": {
        f"{RUNS_ON} && {CHANGED} && !github.event.pull_request.draft && needs.image-scan.outputs.built == 'true'"
    },
    "scheduled.yml:integration-tests-pooler": {WEEKLY},
    "scheduled.yml:restart-load-test": {WEEKLY},
    "scheduled.yml:mutation-tests": {"needs.mutation-plan.outputs.count != '0'"},
    "scheduled.yml:bats": {NIGHTLY},
}
# One `make` command whose exit status reaches the step: its arguments, and at most a `tee` (the run shell has pipefail).
MAKE_LINE = re.compile(r"^make ((?:[\w./=\"$ -])+?)(?: 2>&1 \| tee \S+)?$")
MARKER = re.compile(r"^\s*(?:\{\{-?\s*/\*\s*)?#?\s*lane:\s*([a-z0-9-]+)", re.MULTILINE)


def read_lanes(path):
    lanes, problems = set(), []
    if not path.is_file():
        return lanes, [f"{path}: the lane list is missing"]
    for number, raw in enumerate(path.read_text().splitlines(), start=1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split()
        if len(parts) != 2 or parts[0] not in ("gate", "analysis", "ci"):
            problems.append(f"{path}:{number}: expected `gate <name>`, `analysis <name>` or `ci <name>`, found `{line}`")
            continue
        lanes.add((parts[0], parts[1]))
    return lanes, problems


def load(path):
    return yaml.safe_load(path.read_text()) if path.is_file() else {}


def markers(path):
    return set(MARKER.findall(path.read_text())) if path.is_file() else set()


def sync_pairs(root):
    chart = root / CHART / "files"
    pairs = [(root / SPEC, chart / "openapi-spec.txt"), (root / ROUTES, chart / "routes.json")]
    scripts = sorted(path for path in (root / SCRIPTS).iterdir() if path.suffix in {".js", ".toml"})
    pairs += [(source, chart / "deployed-smoke" / source.name) for source in scripts]
    return pairs


def condition(node):
    text = str(node.get("if", "")).strip()
    if text.startswith("${{") and text.endswith("}}"):
        text = text[3:-2]
    return " ".join(text.split())


def binding(node, allowed):
    return node.get("continue-on-error", False) is False and condition(node) in allowed


def line_targets(line):
    """The targets of one `make` command whose exit status reaches the step."""
    match = MAKE_LINE.match(line.strip())
    words = match.group(1).split() if match else []
    if any(word.startswith("-") for word in words):
        return set()
    return {word for word in words if "=" not in word}


def made_targets(workflow, allowed):
    """The make targets that a step of a binding job runs with their exit status kept."""
    jobs = [job for job in (workflow.get("jobs") or {}).values() if binding(job, allowed)]
    steps = [step for job in jobs for step in job.get("steps") or [] if binding(step, allowed)]
    lines = [line for step in steps for line in str(step.get("run", "")).splitlines()]
    return set().union(*map(line_targets, lines))


def triggered(workflow, event):
    # YAML 1.1 reads the key `on` as the boolean true.
    events = workflow.get("on", workflow.get(True)) or {}
    if event not in events:
        return False
    filters = events.get(event) if isinstance(events, dict) else None
    if not isinstance(filters, dict):
        return True
    return not {"paths", "paths-ignore", "branches-ignore"} & set(filters) and "main" in filters.get("branches", ["main"])


def ci_targets(makefile):
    text = makefile.read_text() if makefile.is_file() else ""
    return {word for line in re.findall(r"^CI_[A-Z_]+_TARGETS :?= (.*)$", text, re.MULTILINE) for word in line.split()}


def check_ci(root, lanes):
    if not (root / "Makefile").is_file() and not (root / WORKFLOWS).is_dir():
        return []
    problems = []
    listed = {name for kind, name in lanes if kind == "ci"}
    required = {f"{workflow}:{target}" for workflow, (_, targets) in CI_LANES.items() for target in targets}
    for name in sorted(required - listed):
        problems.append(f"{LANES}: the ci lane `{name}` is not listed (a lane was removed)")
    in_make_ci = ci_targets(root / "Makefile")
    for name in sorted(listed):
        workflow_name, _, target = name.partition(":")
        event = CI_LANES.get(workflow_name, ("pull_request", ()))[0]
        workflow = load(root / WORKFLOWS / workflow_name)
        if not workflow:
            problems.append(f"{WORKFLOWS / workflow_name}: missing, the ci lane `{name}` is gone")
            continue
        if not triggered(workflow, event):
            problems.append(f"{WORKFLOWS / workflow_name}: the ci lane `{name}` is not started by every {event}")
        if target not in made_targets(workflow, CONDITIONS | LANE_CONDITIONS.get(name, set())):
            problems.append(f"{WORKFLOWS / workflow_name}: no binding step runs `make {target}` (ci lane `{name}`)")
        if event == "pull_request" and target not in in_make_ci:
            problems.append(f"Makefile: `{target}` is no target of make ci (ci lane `{name}`)")
    return problems


def check(root):
    problems = []
    lanes, found = read_lanes(root / LANES)
    problems += found
    for kind, name in sorted(REQUIRED - lanes):
        problems.append(f"{LANES}: the {kind} lane `{name}` is not listed (a lane was removed)")
    chart = root / CHART
    values = load(chart / "values.yaml")
    gate_lanes = ((values.get("gate") or {}).get("lanes")) or {}
    declared_gate = {name for kind, name in lanes if kind == "gate"}
    declared_analysis = {name for kind, name in lanes if kind == "analysis"}
    job_markers = markers(chart / "templates/gate-jobs.yaml.txt")
    analysis_markers = markers(chart / "templates/analysis.yaml.txt")
    test = (load(chart / "values-test.yaml").get("gate")) or {}
    if test.get("enabled") is not True:
        problems.append(f"{CHART}/values-test.yaml: gate.enabled must be true: a TEST deploy runs the gate")
    for name in sorted(declared_gate):
        if name not in gate_lanes:
            problems.append(f"{CHART}/values.yaml: the gate lane `{name}` has no entry under gate.lanes")
            continue
        if not (gate_lanes[name] or {}).get("deadlineSeconds"):
            problems.append(f"{CHART}/values.yaml: the gate lane `{name}` has no deadlineSeconds")
        if name not in job_markers:
            problems.append(f"{CHART}/templates/gate-jobs.yaml.txt: no `# lane: {name}` definition")
        if (((test.get("lanes") or {}).get(name)) or {}).get("enabled") is False:
            problems.append(f"{CHART}/values-test.yaml: the gate lane `{name}` is switched off")
    for name in sorted(set(gate_lanes) - declared_gate):
        problems.append(f"{CHART}/values.yaml: gate.lanes.{name} is an undeclared Job: list it in {LANES}")
    for name in sorted(job_markers - declared_gate):
        problems.append(f"{CHART}/templates/gate-jobs.yaml.txt: lane `{name}` is not listed in {LANES}")
    for name in sorted(declared_analysis - analysis_markers):
        problems.append(f"{CHART}/templates/analysis.yaml.txt: no `# lane: {name}` definition")
    for name in sorted(analysis_markers - declared_analysis):
        problems.append(f"{CHART}/templates/analysis.yaml.txt: lane `{name}` is not listed in {LANES}")
    prod = load(chart / "values-prod.yaml")
    steps = ((prod.get("rollout") or {}).get("canary") or {}).get("steps") or ((values.get("rollout") or {}).get("canary") or {}).get("steps") or []
    if not any(isinstance(step, dict) and step.get("analysis") == "canary-smoke" for step in steps):
        problems.append(f"{CHART}: the canary steps of production run no `analysis: canary-smoke` step")
    for source, copy in sync_pairs(root):
        if not source.is_file():
            problems.append(f"{source}: missing")
        elif not copy.is_file() or copy.read_bytes() != source.read_bytes():
            problems.append(f"{copy}: differs from {source}; run scripts/service/check-gate-lanes.py --sync")
    return problems + check_ci(root, lanes)


def main(argv):
    parser = argparse.ArgumentParser(description="Check the lanes of the post-deploy gate.")
    parser.add_argument("--root", default=".", help="the repository root (default: the current directory)")
    parser.add_argument("--sync", action="store_true", help="refresh the copies under the chart's files/ directory")
    try:
        args = parser.parse_args(argv)
    except SystemExit as error:
        return 0 if error.code == 0 else 2
    root = Path(args.root)
    if not (root / CHART / "Chart.yaml").is_file():
        print(f"check-gate-lanes: {root / CHART} is not a chart directory", file=sys.stderr)
        return 2
    if args.sync:
        for source, copy in sync_pairs(root):
            copy.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, copy)
    problems = check(root)
    for problem in problems:
        print(f"check-gate-lanes: {problem}", file=sys.stderr)
    if problems:
        return 1
    print("check-gate-lanes: every lane is declared, defined, enabled in TEST and in sync")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
