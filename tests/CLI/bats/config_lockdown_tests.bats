#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'
load 'config_lockdown_fixture'

# Config lockdown (#451): locked files need the approved-config-change label, while protected thresholds
# and production security defaults fail the gate even with the label.

teardown() {
  [ -z "${TEMP_REPO:-}" ] || rm -rf "$TEMP_REPO"
  [ -z "${OTHER_REPO:-}" ] || rm -rf "$OTHER_REPO"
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

@test "renaming a locked file without approval fails and names the old path" {
  setup_lockdown_repo
  git -C "$TEMP_REPO" mv psalm.xml psalm-old.xml
  commit_all

  run_lockdown

  assert_failure
  assert_output --partial "Modification of locked configuration file is not allowed: psalm.xml"
}

@test "changing the validator script without approval fails" {
  setup_lockdown_repo
  echo "# tampered" >> "$TEMP_REPO/scripts/validate-configuration.sh"
  commit_all

  run_lockdown

  assert_failure
  assert_output --partial "Modification of locked configuration file is not allowed: scripts/validate-configuration.sh"
}

@test "changing the Config lockdown workflow without approval fails" {
  setup_lockdown_repo
  git -C "$TEMP_REPO" checkout -q main
  echo "name: Config lockdown" > "$TEMP_REPO/.github/workflows/config-lockdown.yml"
  git -C "$TEMP_REPO" add -A
  git -C "$TEMP_REPO" commit -q -m "add workflow"
  git -C "$TEMP_REPO" checkout -q feature
  git -C "$TEMP_REPO" rebase -q main
  echo "# tampered" >> "$TEMP_REPO/.github/workflows/config-lockdown.yml"
  commit_all

  run_lockdown

  assert_failure
  assert_output --partial "Modification of locked configuration file is not allowed: .github/workflows/config-lockdown.yml"
}

@test "CONFIG_LOCKDOWN_ROOT makes the validator check another checkout" {
  setup_lockdown_repo
  first="$TEMP_REPO"
  setup_lockdown_repo
  OTHER_REPO="$first"
  echo "changed" >> "$TEMP_REPO/psalm.xml"
  commit_all

  run env -u CONFIG_CHANGE_APPROVED CI=true BASE_REF=main CONFIG_LOCKDOWN_ROOT="$TEMP_REPO" \
    "$first/scripts/validate-configuration.sh"

  assert_failure
  assert_output --partial "Project root: $TEMP_REPO"
  assert_output --partial "Modification of locked configuration file is not allowed: psalm.xml"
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
  assert_output --partial "Invariant violated in infection.json5: cannot be parsed strictly: duplicate key 'minMsi'"
}

@test "a weaker duplicate minMsi key on the same line fails even with approval" {
  setup_lockdown_repo
  sed -i 's/"minMsi": 100,/"minMsi": 100, "minMsi": 50,/' "$TEMP_REPO/infection.json5"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in infection.json5: cannot be parsed strictly: duplicate key 'minMsi'"
}

@test "a comment in infection.json5 fails even with approval" {
  setup_lockdown_repo
  sed -i 's|"minMsi": 100,|"minMsi": 100, // "minMsi": 50|' "$TEMP_REPO/infection.json5"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in infection.json5: cannot be parsed strictly: comments are not allowed"
}

@test "a when@prod allow_origin that is not read from the environment fails" {
  setup_lockdown_repo
  python3 - "$TEMP_REPO/config/packages/nelmio_cors.yaml" <<'PY'
import sys
path = sys.argv[1]
text = open(path).read()
head, tail = text.split("when@prod:")
tail = tail.replace("['%env(CORS_ALLOW_ORIGIN)%']", "['^https?://.*$']")
open(path, "w").write(head + "when@prod:" + tail)
PY
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "allow_origin must be read from CORS_ALLOW_ORIGIN (when@prod.nelmio_cors.defaults.allow_origin)"
}

@test "a hard-coded paths allow_origin in nelmio_cors.yaml fails" {
  setup_lockdown_repo
  printf '%s\n' "  paths:" "    '^/api':" "      allow_origin: ['https://example.com']" >> "$TEMP_REPO/config/packages/nelmio_cors.yaml"
  python3 - "$TEMP_REPO/config/packages/nelmio_cors.yaml" <<'PY'
import sys
path = sys.argv[1]
text = open(path).read()
extra = "  paths:" + text.split("  paths:", 1)[1]
text = text.split("  paths:", 1)[0]
text = text.replace("when@dev:", extra.rstrip("\n") + "\nwhen@dev:", 1)
open(path, "w").write(text)
PY
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "allow_origin must be read from CORS_ALLOW_ORIGIN"
}

@test "a duplicate YAML key in nelmio_cors.yaml fails" {
  setup_lockdown_repo
  printf '%s\n' "when@prod:" "  nelmio_cors:" "    defaults:" "      allow_origin: ['.*']" >> "$TEMP_REPO/config/packages/nelmio_cors.yaml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "config/packages/nelmio_cors.yaml: cannot be parsed strictly: duplicate key 'when@prod'"
}

@test "a permissive CORS_ALLOW_ORIGIN in the production compose file fails" {
  setup_lockdown_repo
  echo "      CORS_ALLOW_ORIGIN: '.*'" >> "$TEMP_REPO/docker-compose.prod.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in docker-compose.prod.yml: service php must keep CORS_ALLOW_ORIGIN fail-closed or a pass-through"
}

@test "app-prod running with APP_ENV dev fails" {
  setup_lockdown_repo
  sed -i 's/APP_ENV: prod/APP_ENV: dev/' "$TEMP_REPO/docker-compose.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in docker-compose.yml: service app-prod must run with APP_ENV=prod"
}

@test "the php service running with APP_ENV dev fails" {
  setup_lockdown_repo
  sed -i 's/SERVER_NAME: \${SERVER_NAME:-localhost}/APP_ENV: dev/' "$TEMP_REPO/docker-compose.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in docker-compose.yml: service php must run with APP_ENV=prod"
}

@test "APP_ENV dev in the production compose file fails even with approval" {
  setup_lockdown_repo
  echo "      APP_ENV: dev" >> "$TEMP_REPO/docker-compose.prod.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in docker-compose.prod.yml: service php must run with APP_ENV=prod"
}

@test "prod defaults only in another Dockerfile stage fails" {
  setup_lockdown_repo
  sed -i 's/^ENV APP_ENV=prod$/ENV APP_ENV=dev/; s/^ENV APP_ENV=dev \\$/ENV APP_ENV=prod \\/' "$TEMP_REPO/Dockerfile"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in Dockerfile: the base image stage must default to APP_ENV=prod"
}

@test "APP_DEBUG enabled in the frankenphp_prod stage fails" {
  setup_lockdown_repo
  sed -i 's/^ENV FRANKENPHP_CONFIG=.*/&\nENV APP_DEBUG=1/' "$TEMP_REPO/Dockerfile"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in Dockerfile: APP_DEBUG must not be enabled in production configuration (frankenphp_prod)"
}

@test "APP_DEBUG=On in .env fails" {
  setup_lockdown_repo
  echo "APP_DEBUG=On" >> "$TEMP_REPO/.env"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in .env: APP_DEBUG must not be enabled"
}

@test "a weaker duplicate phpinsights key (the effective last value) fails even with approval" {
  setup_lockdown_repo
  sed -i "s/'min-complexity' => 94,/'min-complexity' => 94,\n        'min-complexity' => 50,/" "$TEMP_REPO/phpinsights.php"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in phpinsights.php: min-complexity must not be lowered (minimum 94, found 50)"
}

@test "a commented phpinsights minimum does not hide a lower computed value" {
  setup_lockdown_repo
  sed -i "s|    'min-complexity' => 94,|    // 'min-complexity' => 94,\n    'min-' . 'complexity' => 50,|" "$TEMP_REPO/phpinsights.php"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in phpinsights.php: min-complexity must not be lowered"
}

@test "a lowered phpinsights tests minimum fails even with approval" {
  setup_lockdown_repo
  sed -i "s/'min-complexity' => 95/'min-complexity' => 94/" "$TEMP_REPO/phpinsights-tests.php"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in phpinsights-tests.php: min-complexity must not be lowered"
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

@test "APP_DEBUG=TRUE in .env fails even with approval" {
  setup_lockdown_repo
  echo "APP_DEBUG=TRUE" >> "$TEMP_REPO/.env"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in .env: APP_DEBUG must not be enabled"
}

@test "an APP_DEBUG shell default of 1 in the production compose file fails" {
  setup_lockdown_repo
  echo '      APP_DEBUG: ${APP_DEBUG:-1}' >> "$TEMP_REPO/docker-compose.prod.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in docker-compose.prod.yml: APP_DEBUG must not be enabled"
}

@test "a bare list-form APP_DEBUG in the production compose file fails closed" {
  setup_lockdown_repo
  printf '%s\n' "services:" "  php:" "    environment:" "      - APP_SECRET=x" "      - APP_DEBUG" > "$TEMP_REPO/docker-compose.prod.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in docker-compose.prod.yml: service php must not inherit APP_DEBUG from the host"
}

@test "a default-less APP_DEBUG reference in the production compose file fails closed" {
  setup_lockdown_repo
  echo '      APP_DEBUG: ${APP_DEBUG}' >> "$TEMP_REPO/docker-compose.prod.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "service php must not inherit APP_DEBUG from the host"
}

@test "an APP_DEBUG shell default of 0 in the production compose file passes" {
  setup_lockdown_repo
  echo '      APP_DEBUG: ${APP_DEBUG:-0}' >> "$TEMP_REPO/docker-compose.prod.yml"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_success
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
import json, subprocess, sys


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
    decoded = subprocess.run(["php", "-r", php, path], check=True,
                             capture_output=True, text=True).stdout
    return json.loads(decoded)


doc = load_yaml(sys.argv[1])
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
if not {"opened", "reopened", "synchronize", "edited", "labeled", "unlabeled"} <= set(
    triggers["pull_request"]["types"]
):
    problems.append("pull_request types")
if triggers["pull_request"]["branches"] != ["main"]:
    problems.append("pull_request branches")
if doc["permissions"] != {"contents": "read"}:
    problems.append("top-level permissions")
if "timeout-minutes" not in job:
    problems.append("timeout")
checkouts = [s for s in job["steps"] if "actions/checkout@" in s.get("uses", "")]
if len(checkouts) != 2:
    problems.append("expected a head checkout and a base validator checkout")
for checkout in checkouts:
    if checkout["with"].get("persist-credentials") is not False:
        problems.append("persist-credentials")
if not any(c["with"].get("path") == ".config-lockdown-base" for c in checkouts):
    problems.append("base validator checkout path")
run = [s for s in job["steps"] if "validate-configuration.sh" in s.get("run", "")][0]
if "${{" in run["run"]:
    problems.append("expression inside run")
if "CONFIG_LOCKDOWN_ROOT" not in run["run"] or ".config-lockdown-base" not in run["run"]:
    problems.append("base validator selection")
if "approved-config-change" not in run["env"]["CONFIG_CHANGE_APPROVED"]:
    problems.append("label env")
if "BASE_REF" not in run["env"]:
    problems.append("BASE_REF env")
print("\n".join(problems))
sys.exit(1 if problems else 0)
PY
  assert_success
}
