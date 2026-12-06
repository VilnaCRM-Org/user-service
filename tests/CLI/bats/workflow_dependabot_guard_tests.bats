#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

# Dependabot pull requests must run the same required checks as every other pull request (#445).
# A `dependabot[bot]` guard is allowed only where the guarded job or step genuinely needs something
# a Dependabot pull request does not get: a repository secret or a write-capable token. Every
# allowed guard is listed below with its reason, so a new one is a deliberate, reviewed change.
#
#   <workflow file>|<job id>|<step name or *>|<reason>
ALLOWED_GUARDS='
graphql-spec-commit.yml|*|*|workflow_run job that pushes with the App token (secrets.VILNACRM_APP_*)
lint-fixes-commit.yml|*|*|workflow_run job that pushes with the App token and GPG (secrets.*)
openapi-spec-commit.yml|*|*|workflow_run job that pushes with the App token (secrets.VILNACRM_APP_*)
graphql-diff.yml|graphql-inspector|*|creates a check run (checks: write); the Dependabot token is read-only
psalm.yml|psalm|Upload Security Analysis results to GitHub|uploads SARIF (security-events: write); the Dependabot token is read-only
tests.yml|tests|Copy unit coverage report to host|only feeds the Codecov upload, which needs secrets.CODECOV_TOKEN
tests.yml|tests|Upload code coverage to Codecov|needs secrets.CODECOV_TOKEN, which Dependabot pull requests do not get
'

setup() {
  workflows_dir="${WORKFLOWS_DIR:-.github/workflows}"
  checker="$BATS_TEST_TMPDIR/check_guards.py"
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


directory, allowed_raw = sys.argv[1], sys.argv[2]
allowed = set()
for line in allowed_raw.strip().splitlines():
    workflow, job, step, _reason = line.split("|", 3)
    allowed.add((workflow, job, step))

def guarded(value):
    # GitHub expression string comparisons ignore case, so 'Dependabot[bot]' guards too.
    return isinstance(value, str) and "dependabot[bot]" in value.lower()

def permitted(workflow, job, step):
    return any(
        (workflow, j, s) in allowed
        for j in (job, "*")
        for s in (step, "*")
    )

violations = []
paths = glob.glob(os.path.join(directory, "*.yml")) + glob.glob(os.path.join(directory, "*.yaml"))
for path in sorted(paths):
    workflow = os.path.basename(path)
    document = load_yaml(path) or {}
    for job_id, job in (document.get("jobs") or {}).items():
        if guarded(job.get("if")) and not permitted(workflow, job_id, "*"):
            violations.append(f"{workflow}:{job_id}: job-level dependabot[bot] guard")
        for step in job.get("steps") or []:
            if guarded(step.get("if")):
                name = step.get("name") or step.get("uses") or step.get("run", "")[:40]
                if not permitted(workflow, job_id, name):
                    violations.append(f"{workflow}:{job_id}: step '{name}' has a dependabot[bot] guard")
print("\n".join(violations))
sys.exit(1 if violations else 0)
PY
}

write_workflow() {
  mkdir -p "$BATS_TEST_TMPDIR/workflows"
  cat > "$BATS_TEST_TMPDIR/workflows/${1:-workflow.yml}"
}

@test "repository workflows only guard Dependabot where a secret or write token is needed" {
  run python3 "$checker" "$workflows_dir" "$ALLOWED_GUARDS"
  assert_success
}

@test "a secret-free step guarded against Dependabot is rejected" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - name: Run tests
        if: ${{ github.event.pull_request.user.login != 'dependabot[bot]' }}
        run: make tests
YAML

  run python3 "$checker" "$BATS_TEST_TMPDIR/workflows" "$ALLOWED_GUARDS"
  assert_failure
  assert_output --partial "workflow.yml:build: step 'Run tests' has a dependabot[bot] guard"
}

@test "a secret-free job guarded against Dependabot is rejected" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    if: ${{ github.event.pull_request.user.login != 'dependabot[bot]' }}
    steps:
      - run: make tests
YAML

  run python3 "$checker" "$BATS_TEST_TMPDIR/workflows" "$ALLOWED_GUARDS"
  assert_failure
  assert_output --partial "workflow.yml:build: job-level dependabot[bot] guard"
}

@test "a workflow without Dependabot guards passes" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - run: make tests
YAML

  run python3 "$checker" "$BATS_TEST_TMPDIR/workflows" "$ALLOWED_GUARDS"
  assert_success
}

@test "a guarded workflow with the .yaml extension is checked too" {
  write_workflow workflow.yaml <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - name: Run tests
        if: ${{ github.event.pull_request.user.login != 'dependabot[bot]' }}
        run: make tests
YAML

  run python3 "$checker" "$BATS_TEST_TMPDIR/workflows" "$ALLOWED_GUARDS"
  assert_failure
  assert_output --partial "workflow.yaml:build: step 'Run tests' has a dependabot[bot] guard"
}

@test "a guard spelled with a different case is rejected too" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    if: ${{ github.event.pull_request.user.login != 'Dependabot[Bot]' }}
    steps:
      - run: make tests
YAML

  run python3 "$checker" "$BATS_TEST_TMPDIR/workflows" "$ALLOWED_GUARDS"
  assert_failure
  assert_output --partial "workflow.yml:build: job-level dependabot[bot] guard"
}
