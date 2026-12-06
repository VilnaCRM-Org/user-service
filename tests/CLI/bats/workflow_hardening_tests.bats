#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

# Workflow hardening (#450): every workflow declares least-privilege permissions, a concurrency group
# and a timeout on every job; no workflow is privileged (workflow_run, pull_request_target); and the
# blocking Workflow lint gate runs actionlint and zizmor without a path filter.

setup() {
  workflows_dir="${WORKFLOWS_DIR:-.github/workflows}"
  checker="$BATS_TEST_TMPDIR/check_hardening.py"
  cat > "$checker" <<'PY'
import glob, json, os, subprocess, sys


def load_yaml(path):
    # PyYAML is tried first; the Symfony YAML component installed by Composer is the fallback.
    try:
        import yaml
    except ImportError:
        yaml = None
    if yaml is not None:
        with open(path, encoding="utf-8") as handle:
            return yaml.safe_load(handle)
    php = ('require "vendor/autoload.php"; echo json_encode('
           'Symfony\\Component\\Yaml\\Yaml::parseFile($argv[1]));')
    try:
        decoded = subprocess.run(["php", "-r", php, path], check=True,
                                 capture_output=True, text=True).stdout
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"Cannot parse {path}: install PyYAML or run composer install ({error})")
    return json.loads(decoded)


def triggers(document):
    # PyYAML reads the bare key `on` as the boolean True.
    value = document.get("on", document.get(True))
    if isinstance(value, str):
        return {value: None}
    if isinstance(value, list):
        return {name: None for name in value}
    return value or {}


# Every workflow uses the generic group: the workflow file identity plus the pull request number,
# or the run id for every other event, so a newer push never replaces a pending run. Only these
# workflows serialise on a fixed group on purpose (one release, one image publication at a time).
GENERIC_GROUP = "${{ github.workflow_ref }}-${{ github.event.pull_request.number || github.run_id }}"
FIXED_GROUPS = {"autorelease.yml": "autorelease", "publish-poc-images.yml": "poc-test-image-publication"}

rule, directory = sys.argv[1], sys.argv[2]
paths = glob.glob(os.path.join(directory, "*.yml")) + glob.glob(os.path.join(directory, "*.yaml"))
problems = []
groups = {}
for path in sorted(paths):
    workflow = os.path.basename(path)
    document = load_yaml(path) or {}
    if rule == "permissions":
        if "permissions" not in document:
            problems.append(f"{workflow}: no top-level permissions")
        scopes = [("top level", document.get("permissions"))]
        scopes += [(f"job {job_id}", job.get("permissions"))
                   for job_id, job in (document.get("jobs") or {}).items() if isinstance(job, dict)]
        for scope, value in scopes:
            if isinstance(value, str) and value.strip() == "write-all":
                problems.append(f"{workflow}: {scope} grants permissions: write-all")
    if rule in ("concurrency", "groups"):
        concurrency = document.get("concurrency")
        group = concurrency.get("group") if isinstance(concurrency, dict) else concurrency
        if not group:
            problems.append(f"{workflow}: no top-level concurrency group")
        elif rule == "groups":
            groups.setdefault(group, []).append(workflow)
            if workflow in FIXED_GROUPS:
                if group != FIXED_GROUPS[workflow]:
                    problems.append(f"{workflow}: the fixed group must stay {FIXED_GROUPS[workflow]!r}")
            elif group != GENERIC_GROUP:
                problems.append(f"{workflow}: the group must be {GENERIC_GROUP!r}")
    if rule == "timeouts":
        for job_id, job in (document.get("jobs") or {}).items():
            if "timeout-minutes" not in job:
                problems.append(f"{workflow}:{job_id}: no timeout-minutes")
    if rule == "triggers":
        for name in triggers(document):
            if name in ("workflow_run", "pull_request_target"):
                problems.append(f"{workflow}: uses the {name} trigger")
print("\n".join(problems))
sys.exit(1 if problems else 0)
PY
}

@test "every workflow declares top-level permissions" {
  run python3 "$checker" permissions "$workflows_dir"
  assert_success
}

@test "every workflow declares a top-level concurrency group" {
  run python3 "$checker" concurrency "$workflows_dir"
  assert_success
}

@test "every concurrency group is the generic per-file group or an allowed fixed group" {
  run python3 "$checker" groups "$workflows_dir"
  assert_success
}

@test "ref-only and pending-replacing concurrency groups are rejected" {
  for group in '${{ github.ref }}' "\${{ format('{0}', github.ref) }}" \
    '${{ github.workflow_ref }}-${{ github.event.pull_request.number || github.ref }}'; do
    dir="$BATS_TEST_TMPDIR/group-$RANDOM"
    mkdir -p "$dir"
    printf '%s\n' 'name: g' 'on: push' 'permissions: {}' 'concurrency:' "  group: $group" 'jobs: {}' > "$dir/g.yml"
    run python3 "$checker" groups "$dir"
    assert_failure
    assert_output --partial "g.yml: the group must be"
  done
}

@test "no two workflows share a name that a concurrency group could be built from" {
  run bash -c "grep -h '^name:' .github/workflows/*.y*ml | sort | uniq -d | grep -v '^name: code quality$'"
  assert_failure
}

@test "every job declares timeout-minutes" {
  run python3 "$checker" timeouts "$workflows_dir"
  assert_success
}

@test "no workflow uses the workflow_run or pull_request_target trigger" {
  run python3 "$checker" triggers "$workflows_dir"
  assert_success
}

@test "a workflow without permissions, concurrency or a job timeout is rejected" {
  mkdir -p "$BATS_TEST_TMPDIR/bad"
  cat > "$BATS_TEST_TMPDIR/bad/bad.yml" <<'YAML'
name: bad
on:
  workflow_run:
    workflows: ['x']
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - run: echo hi
YAML
  for rule in permissions concurrency timeouts triggers; do
    run python3 "$checker" "$rule" "$BATS_TEST_TMPDIR/bad"
    assert_failure
  done
}

@test "a workflow granting write-all at the top level or on a job is rejected" {
  mkdir -p "$BATS_TEST_TMPDIR/writeall-top" "$BATS_TEST_TMPDIR/writeall-job"
  printf '%s\n' 'name: w' 'on: push' 'permissions: write-all' 'jobs:' '  a:' \
    '    runs-on: ubuntu-latest' '    steps:' '      - run: echo hi' > "$BATS_TEST_TMPDIR/writeall-top/w.yml"
  printf '%s\n' 'name: w' 'on: push' 'permissions:' '  contents: read' 'jobs:' '  a:' \
    '    runs-on: ubuntu-latest' '    permissions: write-all' '    steps:' '      - run: echo hi' \
    > "$BATS_TEST_TMPDIR/writeall-job/w.yml"
  run python3 "$checker" permissions "$BATS_TEST_TMPDIR/writeall-top"
  assert_failure
  assert_output --partial "top level grants permissions: write-all"
  run python3 "$checker" permissions "$BATS_TEST_TMPDIR/writeall-job"
  assert_failure
  assert_output --partial "job a grants permissions: write-all"
}

@test "the Workflow lint gate runs on pull requests and pushes to main without a path filter" {
  run grep -nE '^\s+paths(-ignore)?:' .github/workflows/workflow-lint.yml
  assert_failure
  run grep -E '^  pull_request:$' .github/workflows/workflow-lint.yml
  assert_success
  run grep -E '^  push:$' .github/workflows/workflow-lint.yml
  assert_success
  run grep -F "    branches: ['main']" .github/workflows/workflow-lint.yml
  assert_success
  run grep -cF "    branches: ['main']" .github/workflows/workflow-lint.yml
  assert_output "2"
}

@test "the drift checks require one tracked regular file and no symlinks" {
  for wf in openapi-diff graphql-diff; do
    run grep -F 'git ls-files --stage' ".github/workflows/$wf.yml"
    assert_success
    run grep -F "grep -q '^100644 '" ".github/workflows/$wf.yml"
    assert_success
    run grep -F 'if [ -L "$part" ]' ".github/workflows/$wf.yml"
    assert_success
    run grep -F 'git diff --exit-code -- "$spec"' ".github/workflows/$wf.yml"
    assert_success
  done
}

@test "CODEOWNERS covers the workflows and the lint gate" {
  run grep -E '^/\.github/workflows/ @Kravalg @dmytrocraft$' .github/CODEOWNERS
  assert_success
  run grep -E '^/scripts/lint-workflows\.sh @Kravalg @dmytrocraft$' .github/CODEOWNERS
  assert_success
  run grep -E '^/scripts/workflow-lint/ @Kravalg @dmytrocraft$' .github/CODEOWNERS
  assert_success
}

@test "the Workflow lint gate is read-only and does not persist credentials" {
  run grep -F 'persist-credentials: false' .github/workflows/workflow-lint.yml
  assert_success
  run grep -nE '(:[[:space:]]*write([[:space:]]|$)|write-all)' .github/workflows/workflow-lint.yml
  assert_failure
}

@test "the Workflow lint gate runs the lint script directly" {
  run grep -F 'run: bash scripts/lint-workflows.sh' .github/workflows/workflow-lint.yml
  assert_success
}

@test "lint-workflows runs actionlint and zizmor with --min-severity medium and no ignores" {
  run grep -F 'actionlint' scripts/lint-workflows.sh
  assert_success
  run grep -F 'zizmor' scripts/lint-workflows.sh
  assert_success
  run grep -F -e '--min-severity medium' scripts/lint-workflows.sh
  assert_success
  run grep -rnE 'zizmor:[[:space:]]*ignore|actionlint:[[:space:]]*ignore' .github
  assert_failure
  [ ! -e .github/zizmor.yml ] && [ ! -e .github/zizmor.yaml ] && [ ! -e zizmor.yml ] && [ ! -e .github/actionlint.yaml ] && [ ! -e .github/actionlint.yml ]
}

@test "lint-workflows pins both tools by checksum" {
  run grep -E 'actionlint_sha256="[0-9a-f]{64}"' scripts/lint-workflows.sh
  assert_success
  run grep -F -e '--require-hashes' scripts/lint-workflows.sh
  assert_success
  run grep -E -- '--hash=sha256:[0-9a-f]{64}' scripts/workflow-lint/zizmor-requirements.txt
  assert_success
}

@test "make help lists the lint-workflows target" {
  run make help
  assert_success
  assert_output --partial "lint-workflows"
}

@test "the workflow lint script never honours zizmor ignores or config" {
  run grep -F -- '--no-ignores --no-config' scripts/lint-workflows.sh
  assert_success
}

@test "the workflow lint script fails on a seeded unpinned, injectable workflow" {
  dir="$BATS_TEST_TMPDIR/seeded"
  mkdir -p "$dir"
  printf '%s\n' 'name: seeded' 'on: push' 'permissions: write-all' 'jobs:' '  x:' \
    '    runs-on: ubuntu-latest' '    steps:' '      - uses: actions/checkout@v4' \
    '      - run: echo "${{ github.event.head_commit.message }}"' > "$dir/seeded.yml"
  run bash scripts/lint-workflows.sh "$dir"
  assert_failure
  assert_output --partial 'template-injection'
  assert_output --partial 'unpinned-uses'
}

@test "the workflow lint script fails on an error only actionlint reports" {
  run grep -E '^"\$work/actionlint/actionlint" .*"\$\{workflow_files\[@\]\}"' scripts/lint-workflows.sh
  assert_success
  dir="$BATS_TEST_TMPDIR/actionlint-only"
  mkdir -p "$dir"
  # A pinned, read-only workflow that zizmor accepts, with an undefined step output that only actionlint flags.
  printf '%s\n' 'name: actionlint-only' 'on: push' 'permissions: {}' 'jobs:' '  x:' \
    '    runs-on: ubuntu-latest' '    steps:' '      - run: echo "$OUT"' '        env:' \
    '          OUT: ${{ steps.missing.outputs.value }}' > "$dir/actionlint-only.yml"
  run bash scripts/lint-workflows.sh "$dir"
  assert_failure
  assert_output --partial '[expression]'
  assert_output --partial 'steps.missing'
}
