#!/usr/bin/env python3
"""Check the lanes of the post-deploy gate (story 15.7): `make check-gate-lanes`.

The lanes are listed in tests/deployed-smoke/lanes.txt, one `<kind> <name>` per line, kind `gate` (a PostSync Job of a
TEST deploy) or `analysis` (an AnalysisTemplate of the production canary). The check fails when

  * a required lane (smoke, schemathesis, k6-smoke, canary-smoke) is missing from the list: a lane was removed;
  * a listed lane has no definition in the chart (`# lane: <name>` in gate-jobs.yaml.txt or analysis.yaml.txt), no entry
    under `gate.lanes` of values.yaml or no deadline, or is switched off in values-test.yaml;
  * the chart defines a lane that the list does not name: an undeclared Job;
  * the effective canary steps of values-prod.yaml run no `canary-smoke` analysis, or the TEST values leave the gate off;
  * the copy of the smoke scripts or of the OpenAPI snapshot under the chart's files/ differs from its source (a chart
    cannot read outside its directory); `--sync` refreshes the copies.

Usage: check-gate-lanes.py [--root DIR] [--sync]     Exit status: 0 clean, 1 violations, 2 usage error.
"""
import argparse
import re
import shutil
import sys
from pathlib import Path

import yaml

REQUIRED = {("gate", "smoke"), ("gate", "schemathesis"), ("gate", "k6-smoke"), ("analysis", "canary-smoke")}
CHART = Path("deploy/helm/user-service")
LANES = Path("tests/deployed-smoke/lanes.txt")
SCRIPTS = Path("tests/deployed-smoke")
SPEC = Path(".github/openapi-spec/spec.yaml")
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
        if len(parts) != 2 or parts[0] not in ("gate", "analysis"):
            problems.append(f"{path}:{number}: expected `gate <name>` or `analysis <name>`, found `{line}`")
            continue
        lanes.add((parts[0], parts[1]))
    return lanes, problems


def load(path):
    return yaml.safe_load(path.read_text()) if path.is_file() else {}


def markers(path):
    return set(MARKER.findall(path.read_text())) if path.is_file() else set()


def sync_pairs(root):
    chart = root / CHART / "files"
    pairs = [(root / SPEC, chart / "openapi-spec.yaml")]
    pairs += [(source, chart / "deployed-smoke" / source.name) for source in sorted((root / SCRIPTS).glob("*.js"))]
    return pairs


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
    return problems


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
