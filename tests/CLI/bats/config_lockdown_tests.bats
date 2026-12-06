#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'
load 'config_lockdown_fixture'

# Config lockdown (#451): locked files need the approved-config-change label, while protected thresholds
# and production security defaults fail the gate even with the label.

teardown() {
  [ -z "${TEMP_REPO:-}" ] || rm -rf "$TEMP_REPO"
}

@test "unchanged configuration passes" {
  setup_lockdown_repo
  run_lockdown

  assert_success
  assert_output --partial "Protected thresholds and production security defaults hold"
}

@test "a modified locked file fails without approval and names the label" {
  setup_lockdown_repo
  echo "changed" >> "$TEMP_REPO/psalm.xml"
  commit_all

  run_lockdown

  assert_failure
  assert_output --partial "Modification of locked configuration file is not allowed: psalm.xml"
  assert_output --partial "approved-config-change"
}

@test "a modified locked file passes with CONFIG_CHANGE_APPROVED=true" {
  setup_lockdown_repo
  echo "changed" >> "$TEMP_REPO/psalm.xml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_success
  assert_output --partial "changed with approval"
  assert_output --partial "psalm.xml"
}

@test "CONFIG_CHANGE_APPROVED=false does not approve a modified locked file" {
  setup_lockdown_repo
  echo "changed" >> "$TEMP_REPO/psalm.xml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=false

  assert_failure
}

@test "a lowered minMsi fails even with approval" {
  setup_lockdown_repo
  sed -i 's/"minMsi": 100/"minMsi": 99/' "$TEMP_REPO/infection.json5"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in infection.json5: minMsi must be 100"
}

@test "a weaker duplicate minMsi key fails even with approval" {
  setup_lockdown_repo
  sed -i 's/"minMsi": 100,/"minMsi": 100,\n  "minMsi": 50,/' "$TEMP_REPO/infection.json5"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "minMsi must be defined exactly once (found 2)"
}

@test "a weaker duplicate phpinsights key fails even with approval" {
  setup_lockdown_repo
  sed -i "s/'min-complexity' => 94,/'min-complexity' => 94,\n        'min-complexity' => 50,/" "$TEMP_REPO/phpinsights.php"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "min-complexity must be defined exactly once (found 2)"
}

@test "a second, permissive CORS_ALLOW_ORIGIN in .env fails even with approval" {
  setup_lockdown_repo
  echo "CORS_ALLOW_ORIGIN='.*'" >> "$TEMP_REPO/.env"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "CORS_ALLOW_ORIGIN must be defined exactly once (found 2)"
}

@test "a missing minCoveredMsi fails even with approval" {
  setup_lockdown_repo
  sed -i '/minCoveredMsi/d' "$TEMP_REPO/infection.json5"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "minCoveredMsi must be 100"
}

@test "a command-line --min-msi override in the Makefile fails even with approval" {
  setup_lockdown_repo
  echo "	php vendor/bin/infection --min-msi=50" >> "$TEMP_REPO/Makefile"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in Makefile"
}

@test "a command-line --min-covered-msi override in a workflow fails even with approval" {
  setup_lockdown_repo
  echo "      - run: vendor/bin/infection --min-covered-msi=10" > "$TEMP_REPO/.github/workflows/infection.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in .github/workflows/infection.yml"
}

@test "a lowered phpinsights minimum fails even with approval" {
  setup_lockdown_repo
  sed -i "s/'min-complexity' => 94/'min-complexity' => 80/" "$TEMP_REPO/phpinsights.php"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in phpinsights.php: min-complexity"
}

@test "a permissive CORS default fails even with approval" {
  setup_lockdown_repo
  sed -i "s|^CORS_ALLOW_ORIGIN=.*|CORS_ALLOW_ORIGIN='^https?://localhost\$'|" "$TEMP_REPO/.env"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in .env: the CORS_ALLOW_ORIGIN default must stay fail-closed"
}

@test "a hard-coded wildcard CORS origin fails even with approval" {
  setup_lockdown_repo
  sed -i "s|allow_origin: .*|allow_origin: ['*']|" "$TEMP_REPO/config/packages/nelmio_cors.yaml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in config/packages/nelmio_cors.yaml"
}

@test "APP_DEBUG enabled in the production compose file fails even with approval" {
  setup_lockdown_repo
  echo "      APP_DEBUG: 1" >> "$TEMP_REPO/docker-compose.prod.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in docker-compose.prod.yml: APP_DEBUG must not be enabled"
}

@test "APP_DEBUG enabled in the Dockerfile fails" {
  setup_lockdown_repo
  echo "ENV APP_DEBUG=1" >> "$TEMP_REPO/Dockerfile"
  commit_all

  run_lockdown

  assert_failure
  assert_output --partial "Invariant violated in Dockerfile: APP_DEBUG must not be enabled"
}

@test "a production image that no longer defaults to APP_ENV=prod fails" {
  setup_lockdown_repo
  sed -i 's/APP_ENV=prod/APP_ENV=dev/' "$TEMP_REPO/Dockerfile"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "the base image stage must default to APP_ENV=prod"
}

@test "an unresolvable BASE_REF is an error" {
  setup_lockdown_repo

  run env CI=true BASE_REF=origin/does-not-exist "$TEMP_REPO/scripts/validate-configuration.sh"

  assert_failure
  assert_output --partial "BASE_REF 'origin/does-not-exist' does not resolve"
}

@test "the real repository satisfies every value-level invariant" {
  run env -u BASE_REF CONFIG_CHANGE_APPROVED=true ./scripts/validate-configuration.sh

  refute_output --partial "Invariant violated"
  assert_output --partial "Protected thresholds and production security defaults hold"
}

@test "infection.json5 carries minMsi and minCoveredMsi 100 and is a locked file" {
  run grep -E '"minMsi": 100,' infection.json5
  assert_success
  run grep -E '"minCoveredMsi": 100,' infection.json5
  assert_success
  run grep -F '"infection.json5"' scripts/validate-configuration.sh
  assert_success
}

@test "the Makefile infection target no longer duplicates the thresholds" {
  run grep -E -e '--min-(covered-)?msi' Makefile
  assert_failure
}

@test "the Config lockdown workflow is blocking, read-only and uses the approval label" {
  workflow=".github/workflows/config-lockdown.yml"
  run python3 - "$workflow" <<'PY'
import sys, yaml
doc = yaml.safe_load(open(sys.argv[1]))
triggers = doc.get(True) or doc.get("on")
problems = []
if doc["name"] != "Config lockdown":
    problems.append("name")
job = doc["jobs"]["config-lockdown"]
if job["name"] != "Config lockdown":
    problems.append("job name")
for event in ("pull_request", "push"):
    for key in ("paths", "paths-ignore"):
        if key in triggers[event]:
            problems.append(f"{event} has a path filter")
if triggers["pull_request"]["branches"] != ["main"]:
    problems.append("pull_request branches")
if doc["permissions"] != {"contents": "read"}:
    problems.append("top-level permissions")
if "timeout-minutes" not in job:
    problems.append("timeout")
checkout = [s for s in job["steps"] if "actions/checkout@" in s.get("uses", "")][0]
if checkout["with"].get("persist-credentials") is not False:
    problems.append("persist-credentials")
run = [s for s in job["steps"] if "validate-configuration.sh" in s.get("run", "")][0]
if "${{" in run["run"]:
    problems.append("expression inside run")
if "approved-config-change" not in run["env"]["CONFIG_CHANGE_APPROVED"]:
    problems.append("label env")
if "BASE_REF" not in run["env"]:
    problems.append("BASE_REF env")
print("\n".join(problems))
sys.exit(1 if problems else 0)
PY
  assert_success
}
