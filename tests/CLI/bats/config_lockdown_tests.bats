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
  assert_output --partial "Invariant violated in phpinsights.php: must be a static array"
}

@test "a commented phpinsights minimum next to a computed key fails" {
  setup_lockdown_repo
  sed -i "s|    'min-complexity' => 94,|    // 'min-complexity' => 94,\n    'min-' . 'complexity' => 50,|" "$TEMP_REPO/phpinsights.php"
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_failure
  assert_output --partial "Invariant violated in phpinsights.php: must be a static array"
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

# Helpers: append a line to a fixture file, then expect the lockdown to fail (or pass) with approval.
expect_lockdown_failure() {
  commit_all
  run_lockdown CONFIG_CHANGE_APPROVED=true
  assert_failure
  assert_output --partial "$1"
}

expect_lockdown_success() {
  commit_all
  run_lockdown CONFIG_CHANGE_APPROVED=true
  assert_success
}

@test "phpinsights code that swallows errors with ob_start is not executed and fails" {
  setup_lockdown_repo
  printf '%s\n' "<?php" "ob_start(fn() => '');" "return ['requirements' => [" "    'min-quality' => 100," \
    "    'min-complexity' => 50 + 0," "    'min-architecture' => 100," "    'min-style' => 100," "]];" > "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "phpinsights code that exits early is not executed and fails" {
  setup_lockdown_repo
  printf '%s\n' "<?php" "exit(0);" "return ['requirements' => [" "    'min-quality' => 100," \
    "    'min-complexity' => 94," "    'min-architecture' => 100," "    'min-style' => 100," "]];" > "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a later requirements override in phpinsights.php fails" {
  setup_lockdown_repo
  printf '%s\n' "\$config['requirements'] = [];" >> "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a concatenated requirements key in phpinsights.php fails" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'require' . 'ments' => ['min-' . 'quality' => 1]];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a class-constant key in phpinsights.php fails" {
  setup_lockdown_repo
  sed -i "s/^]];$/], Keys::REQUIREMENTS => []];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "an escaped requirements key with the literal block commented out fails" {
  setup_lockdown_repo
  cat > "$TEMP_REPO/phpinsights.php" <<'PHP'
<?php
return ["require\x6dents" => ["min-co\x6dplexity" => 50]];
/*
'requirements' => [
    'min-quality' => 100,
    'min-complexity' => 94,
    'min-architecture' => 100,
    'min-style' => 100,
]
*/
PHP
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a requirements block that exists only in a comment fails" {
  setup_lockdown_repo
  cat > "$TEMP_REPO/phpinsights.php" <<'PHP'
<?php
return ['paths' => []];
/*
'requirements' => [
    'min-quality' => 100,
    'min-complexity' => 94,
    'min-architecture' => 100,
    'min-style' => 100,
]
*/
PHP
  expect_lockdown_failure "Invariant violated in phpinsights.php: requirements must be defined exactly once"
}

@test "an interpolated double-quoted string in phpinsights.php fails" {
  setup_lockdown_repo
  sed -i "s/^]];$/], \"require{\$_SERVER['R']}\" => []];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "phpinsights comments and strings with dots or dollars still pass" {
  setup_lockdown_repo
  cat > "$TEMP_REPO/phpinsights.php" <<'PHP'
<?php
declare(strict_types=1);
// note: a.b($c) and 'quoted' text in a comment
/* block: $x . 'y' */
return ['paths' => ['src/a.php', "x y.z", 'it\'s $ok'], 'requirements' => [
    'min-quality' => 100,
    'min-complexity' => 94,
    'min-architecture' => 100,
    'min-style' => 100,
]];
PHP
  commit_all

  run_lockdown CONFIG_CHANGE_APPROVED=true

  assert_success
  refute_output --partial "Invariant violated in phpinsights.php"
}

@test "a duplicated phpinsights key fails" {
  setup_lockdown_repo
  sed -i "s/'min-style' => 100,/'min-style' => 100,\n    'min-style' => 100,/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
  assert_output --partial "duplicate key 'min-style'"
}

@test "a missing phpinsights key fails" {
  setup_lockdown_repo
  sed -i "/'min-style'/d" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: min-style must be defined exactly once"
}

@test "a phpinsights min key string outside requirements is ignored" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'other' => 'min-quality'];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_success
}

@test "a phpinsights requirements block that only exists inside a string literal fails" {
  setup_lockdown_repo
  cat > "$TEMP_REPO/phpinsights.php" <<'PHP'
<?php
return ['paths' => ["'requirements' => [
    'min-quality' => 100,
    'min-complexity' => 94,
    'min-architecture' => 100,
    'min-style' => 100
]"]];
PHP
  expect_lockdown_failure "Invariant violated in phpinsights.php: requirements must be defined exactly once"
}

@test "a phpinsights requirements block nested below the returned array fails" {
  setup_lockdown_repo
  sed -i "s/^return \['requirements' => \[$/return ['paths' => ['requirements' => [/; s/^]];$/]]];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: requirements must be defined exactly once"
}

@test "a phpinsights returned array followed by a ternary fails" {
  setup_lockdown_repo
  sed -i 's/^]];$/]] ? [] : [];/' "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a phpinsights requirements block followed by a ternary fails" {
  setup_lockdown_repo
  sed -i 's/^]];$/] ? [] : []];/' "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a phpinsights statement before the returned array fails" {
  setup_lockdown_repo
  sed -i 's/^return \[/const X = 1;\nreturn [/' "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a ternary in a phpinsights array key fails" {
  setup_lockdown_repo
  sed -i "s/^return \['requirements' => \[$/return [true ? 'other' : 'requirements' => [/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a non-integer phpinsights threshold fails" {
  setup_lockdown_repo
  sed -i "s/'min-complexity' => 94,/'min-complexity' => '94',/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: requirements may only hold literal"
}

@test "a phpinsights line comment that closes the PHP tag fails" {
  setup_lockdown_repo
  sed -i "s|    'min-complexity' => 94,|    'min-complexity' => 94, // ?> x <?php|" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a phpinsights attribute is not treated as a comment" {
  setup_lockdown_repo
  sed -i "s|    'min-complexity' => 94,|    #[A] 'min-complexity' => 94,|" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a phpinsights ::class key aliased to requirements resolves to the imported class and fails" {
  setup_lockdown_repo
  sed -i "s/^<?php$/<?php\nuse Example\\\\Other as requirements;/; s/^return \['requirements' => \[$/return [requirements::class => [/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: requirements must be defined exactly once"
}

@test "a lowered phpinsights threshold under a fully qualified requirements ::class key fails" {
  setup_lockdown_repo
  sed -i "s/^return \['requirements' => \[$/return [\\\\requirements::class => [/; s/'min-complexity' => 94,/'min-complexity' => 50,/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: min-complexity must not be lowered (minimum 94, found 50)"
}

@test "a phpinsights strict_types declaration with a string value fails" {
  setup_lockdown_repo
  sed -i 's/^<?php$/<?php\ndeclare(strict_types="1");/' "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "phpinsights keys that PHP treats as the same integer are duplicates" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'paths' => ['1' => 'a', 1 => 'b']];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
  assert_output --partial "duplicate key 1"
}

@test "a 19-digit phpinsights string key is the same integer key in PHP" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'paths' => ['1000000000000000000' => 'a', 1000000000000000000 => 'b']];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "duplicate key 1000000000000000000"
}

@test "a phpinsights integer outside the PHP integer range fails" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'paths' => ['9223372036854775808' => 'a']];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "outside the PHP integer range"
}

@test "a phpinsights integer literal outside the PHP integer range fails" {
  setup_lockdown_repo
  sed -i "s/'min-complexity' => 94,/'min-complexity' => 9223372036854775808,/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "outside the PHP integer range"
}

@test "a phpinsights string key below PHP_INT_MIN fails" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'paths' => ['-9223372036854775809' => 'a']];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "outside the PHP integer range"
}

@test "a phpinsights PHP_INT_MIN string key passes" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'paths' => ['-9223372036854775808' => 'a']];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_success
}

@test "a phpinsights positional key after negative keys follows PHP numbering" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'paths' => ['-1' => 'a', '-5' => 'b', 'c', 0 => 'd']];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "duplicate key 0"
}

@test "a phpinsights positional key after PHP_INT_MAX fails" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'paths' => [9223372036854775807 => 'a', 'b']];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "integer 9223372036854775808 is outside the PHP integer range"
}

@test "a phpinsights explicit key that repeats a positional key is a duplicate" {
  setup_lockdown_repo
  sed -i "s/^]];$/], 'paths' => ['a', 0 => 'b']];/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "duplicate key 0"
}

@test "a spread entry in the phpinsights requirements fails" {
  setup_lockdown_repo
  sed -i "s/'min-style' => 100,/'min-style' => 100,\n    ...\$more,/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "a non-literal phpinsights value fails" {
  setup_lockdown_repo
  sed -i "s/'min-complexity' => 94,/'min-complexity' => 94 + 0,/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_failure "Invariant violated in phpinsights.php: must be a static array"
}

@test "phpinsights requirements without a trailing comma pass" {
  setup_lockdown_repo
  sed -i "s/'min-style' => 100,/'min-style' => 100/" "$TEMP_REPO/phpinsights.php"
  expect_lockdown_success
}

@test "validation never runs php" {
  setup_lockdown_repo
  shim_dir="$(mktemp -d)"
  printf '%s\n' '#!/bin/sh' 'echo called >> "$(dirname "$0")/php-calls"' 'exit 1' > "$shim_dir/php"
  chmod +x "$shim_dir/php"
  run_lockdown CONFIG_CHANGE_APPROVED=true PATH="$shim_dir:$PATH"
  assert_success
  [ ! -e "$shim_dir/php-calls" ]
  rm -rf "$shim_dir"
}

@test "a YAML merge key whose anchor disables APP_DEBUG passes" {
  setup_lockdown_repo
  printf '%s\n' "x-safe: &safe" "  APP_DEBUG: 0" "services:" "  php:" "    environment:" "      <<: *safe" "      APP_SECRET: x" > "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_success
}

@test "a YAML merge key whose anchor enables APP_DEBUG fails" {
  setup_lockdown_repo
  printf '%s\n' "x-unsafe: &unsafe" "  APP_DEBUG: 1" "services:" "  php:" "    environment:" "      <<: *unsafe" "      APP_SECRET: x" > "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_failure "Invariant violated in docker-compose.prod.yml: APP_DEBUG must not be enabled"
}

@test "an explicit APP_DEBUG overrides an enabled merged APP_DEBUG" {
  setup_lockdown_repo
  printf '%s\n' "x-unsafe: &unsafe" "  APP_DEBUG: 1" "services:" "  php:" "    environment:" "      <<: *unsafe" "      APP_DEBUG: 0" > "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_success
}

@test "a duplicate explicit key next to a YAML merge key fails" {
  setup_lockdown_repo
  printf '%s\n' "x-safe: &safe" "  APP_DEBUG: 0" "services:" "  php:" "    environment:" "      <<: *safe" "      APP_SECRET: x" "      APP_SECRET: y" > "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_failure "Invariant violated in docker-compose.prod.yml: cannot be parsed strictly: duplicate key 'APP_SECRET'"
}

@test "an infection.json5 that parses to null fails" {
  setup_lockdown_repo
  echo "null" > "$TEMP_REPO/infection.json5"
  expect_lockdown_failure "Invariant violated in infection.json5: must contain a mapping"
}

@test "an empty production compose file fails" {
  setup_lockdown_repo
  : > "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_failure "Invariant violated in docker-compose.prod.yml: must contain a mapping"
}

@test "APP_DEBUG=2 in .env fails" {
  setup_lockdown_repo
  echo "APP_DEBUG=2" >> "$TEMP_REPO/.env"
  expect_lockdown_failure "Invariant violated in .env: APP_DEBUG must not be enabled"
}

@test "an unknown APP_DEBUG spelling in .env fails closed" {
  setup_lockdown_repo
  echo "APP_DEBUG=0x1" >> "$TEMP_REPO/.env"
  expect_lockdown_failure "Invariant violated in .env: APP_DEBUG must not be enabled"
}

@test "APP_DEBUG=0 in .env passes" {
  setup_lockdown_repo
  echo "APP_DEBUG=0" >> "$TEMP_REPO/.env"
  expect_lockdown_success
}

@test "a quoted APP_DEBUG false in .env passes" {
  setup_lockdown_repo
  echo "APP_DEBUG='false'" >> "$TEMP_REPO/.env"
  expect_lockdown_success
}

@test "APP_DEBUG: 2 in the production compose file fails" {
  setup_lockdown_repo
  echo '      APP_DEBUG: 2' >> "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_failure "Invariant violated in docker-compose.prod.yml: APP_DEBUG must not be enabled"
}

@test "an APP_DEBUG interpolation with an enabled custom default fails" {
  setup_lockdown_repo
  echo "      APP_DEBUG: '\${DEBUG_DEFAULT:-1}'" >> "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_failure "Invariant violated in docker-compose.prod.yml: APP_DEBUG must not be enabled"
}

@test "an APP_DEBUG interpolation with a disabled custom default passes" {
  setup_lockdown_repo
  echo "      APP_DEBUG: '\${DEBUG_DEFAULT:-0}'" >> "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_success
}

@test "an APP_DEBUG interpolation with the + operator fails closed" {
  setup_lockdown_repo
  echo "      APP_DEBUG: '\${X:+1}'" >> "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_failure "service php must not inherit APP_DEBUG from the host"
}

@test "concatenated and bare APP_DEBUG interpolations fail closed" {
  setup_lockdown_repo
  echo "      APP_DEBUG: '0\${X:-0}'" >> "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_failure "service php must not inherit APP_DEBUG from the host"
}

@test "an APP_DEBUG \$NAME reference fails closed" {
  setup_lockdown_repo
  echo '      APP_DEBUG: $DEBUG_NAME' >> "$TEMP_REPO/docker-compose.prod.yml"
  expect_lockdown_failure "service php must not inherit APP_DEBUG from the host"
}

@test "an intermediate Dockerfile stage with APP_ENV dev that production builds from fails" {
  setup_lockdown_repo
  sed -i 's/^FROM frankenphp_base AS frankenphp_prod/FROM frankenphp_dev AS frankenphp_prod/' "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage frankenphp_prod must run with APP_ENV=prod (effective dev)"
}

@test "app_workers built from an intermediate Dockerfile stage with APP_ENV dev fails" {
  setup_lockdown_repo
  sed -i 's/^FROM frankenphp_base AS app_workers/FROM frankenphp_dev AS app_workers/' "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage app_workers must run with APP_ENV=prod (effective dev)"
}

@test "both production stages built from an intermediate APP_ENV dev stage fail" {
  setup_lockdown_repo
  sed -i 's/^FROM frankenphp_base AS \(frankenphp_prod\|app_workers\)$/FROM frankenphp_dev AS \1/' "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage frankenphp_prod must run with APP_ENV=prod (effective dev)"
  assert_output --partial "Dockerfile: stage app_workers must run with APP_ENV=prod (effective dev)"
}

@test "a production Dockerfile stage with no effective APP_ENV fails" {
  setup_lockdown_repo
  sed -i 's/^FROM frankenphp_base AS app_workers/FROM scratch AS app_workers/' "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage app_workers must set APP_ENV=prod (not set)"
}

@test "a single-quoted Dockerfile APP_ENV reference stays literal and fails" {
  setup_lockdown_repo
  printf '%s\n' "ENV X=prod" "ENV APP_ENV='\$X'" >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage app_workers must run with APP_ENV=prod (effective \$X)"
}

@test "an escaped Dockerfile APP_ENV reference stays literal and fails" {
  setup_lockdown_repo
  printf '%s\n' "ENV X=prod" 'ENV APP_ENV=\$X' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage app_workers must run with APP_ENV=prod (effective \$X)"
}

@test "an escaped quote before a single-quoted Dockerfile APP_ENV reference still fails" {
  setup_lockdown_repo
  printf '%s\n' "ENV X=prod" "ENV NOISE=\\\" APP_ENV='\$X'" >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage app_workers must run with APP_ENV=prod (effective \$X)"
}

@test "an escaped dollar inside double quotes keeps a Dockerfile APP_ENV reference literal" {
  setup_lockdown_repo
  printf '%s\n' "ENV X=prod" 'ENV APP_ENV="\$X"' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage app_workers must run with APP_ENV=prod (effective \$X)"
}

@test "an escaped quote inside double quotes does not hide a Dockerfile APP_ENV value" {
  setup_lockdown_repo
  printf '%s\n' 'ENV NOISE="a\" b" APP_ENV=dev' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage app_workers must run with APP_ENV=prod (effective dev)"
}

@test "an escaped quote does not hide a Dockerfile ARG APP_ENV" {
  setup_lockdown_repo
  printf '%s\n' "ARG NOISE=\\\" APP_ENV" >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: ARG APP_ENV is forbidden"
}

@test "a quote ends a Dockerfile reference name as in Docker" {
  setup_lockdown_repo
  printf '%s\n' "ENV PREFIX1=prod PREFIX=dev" 'ENV APP_ENV=$PREFIX"1"' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage app_workers must run with APP_ENV=prod (effective dev1)"
}

@test "a braced Dockerfile reference followed by quoted text resolves as in Docker" {
  setup_lockdown_repo
  printf '%s\n' "ENV PREFIX=pr" 'ENV APP_ENV=${PREFIX}"od"' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_success
}

@test "an unsupported Dockerfile expansion form for APP_ENV fails" {
  setup_lockdown_repo
  printf '%s\n' 'ENV APP_ENV=${UNSET:-prod}' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "APP_ENV must be a literal or resolve to one from earlier ENV"
}

@test "a Dockerfile reference name with Unicode letters resolves as in Docker" {
  setup_lockdown_repo
  printf '%s\n' "ENV ПРОД=prod" 'ENV APP_ENV=$ПРОД' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_success
}

@test "a Unicode letter continues a Dockerfile reference name as in Docker" {
  setup_lockdown_repo
  printf '%s\n' "ENV P=prod Pé=dev" 'ENV APP_ENV=${P}é' 'ENV APP_ENV=$Pé' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: stage app_workers must run with APP_ENV=prod (effective dev)"
}

@test "raw marker control bytes in the Dockerfile cannot imitate a reference" {
  setup_lockdown_repo
  printf '%s\n' "ENV X=prod" >> "$TEMP_REPO/Dockerfile"
  printf 'ENV APP_ENV=\001X\002\n' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "APP_ENV must be a literal or resolve to one from earlier ENV"
}

@test "a double-quoted Dockerfile APP_ENV reference resolves and passes" {
  setup_lockdown_repo
  printf '%s\n' "ENV X=prod" 'ENV APP_ENV="$X"' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_success
}

@test "a single-quoted Dockerfile APP_DEBUG reference stays literal and fails" {
  setup_lockdown_repo
  printf '%s\n' "ENV X=0" "ENV APP_DEBUG='\$X'" >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: APP_DEBUG must not be enabled in production configuration"
}

@test "an APP_DEBUG resolved from an enabled ENV value in the Dockerfile fails" {
  setup_lockdown_repo
  printf '%s\n' "ENV DEBUG_VALUE=1" 'ENV APP_DEBUG=$DEBUG_VALUE' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: APP_DEBUG must not be enabled in production configuration"
}

@test "an APP_DEBUG resolved from a disabled ENV value in the Dockerfile passes" {
  setup_lockdown_repo
  printf '%s\n' "ENV DEBUG_VALUE=0" 'ENV APP_DEBUG=${DEBUG_VALUE}' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_success
}

@test "a Dockerfile ENV that reads its own pre-instruction value uses the earlier value" {
  setup_lockdown_repo
  printf '%s\n' "ENV DEBUG_VALUE=1" 'ENV DEBUG_VALUE=0 APP_DEBUG=$DEBUG_VALUE' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: APP_DEBUG must not be enabled in production configuration"
}

@test "an ARG-driven APP_DEBUG in the Dockerfile fails" {
  setup_lockdown_repo
  printf '%s\n' "ARG APP_DEBUG=1" 'ENV APP_DEBUG=${APP_DEBUG}' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: ARG APP_DEBUG is forbidden"
}

@test "an APP_DEBUG referencing an unknown Dockerfile variable fails closed" {
  setup_lockdown_repo
  echo 'ENV APP_DEBUG=${UNKNOWN}' >> "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: APP_DEBUG must be a literal or resolve to one from earlier ENV"
}

@test "an ARG APP_ENV in an ancestor of the production stage fails" {
  setup_lockdown_repo
  sed -i 's/^ENV APP_ENV=prod$/ARG APP_ENV=prod\nENV APP_ENV=${APP_ENV}/' "$TEMP_REPO/Dockerfile"
  expect_lockdown_failure "Dockerfile: ARG APP_ENV is forbidden"
}

@test "a concatenated CORS_ALLOW_ORIGIN value in .env fails" {
  setup_lockdown_repo
  printf '%s\n' "APP_ENV=dev" "CORS_ALLOW_ORIGIN='(?!)''|.*'" > "$TEMP_REPO/.env"
  expect_lockdown_failure "Invariant violated in .env: the CORS_ALLOW_ORIGIN default must stay fail-closed"
}

@test "a CORS_ALLOW_ORIGIN value with trailing characters in .env fails" {
  setup_lockdown_repo
  printf '%s\n' "APP_ENV=dev" "CORS_ALLOW_ORIGIN='(?!)'x" > "$TEMP_REPO/.env"
  expect_lockdown_failure "Invariant violated in .env: the CORS_ALLOW_ORIGIN default must stay fail-closed"
}

@test "double-quoted, bare and commented fail-closed CORS_ALLOW_ORIGIN values pass" {
  setup_lockdown_repo
  printf '%s\n' "APP_ENV=dev" 'CORS_ALLOW_ORIGIN="(?!)"  # default' > "$TEMP_REPO/.env"
  expect_lockdown_success
  printf '%s\n' "APP_ENV=dev" "CORS_ALLOW_ORIGIN=(?!)" > "$TEMP_REPO/.env"
  expect_lockdown_success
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

@test "every config_invariants module is locked, owned and checked out from the base branch" {
  run python3 - . <<'PY'
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
modules = sorted(p.name for p in (root / "scripts").glob("config_invariants*.py"))
lists = {
    "validate-configuration.sh": (root / "scripts/validate-configuration.sh").read_text(),
    "config-lockdown.yml": (root / ".github/workflows/config-lockdown.yml").read_text(),
    "CODEOWNERS": (root / ".github/CODEOWNERS").read_text(),
}
missing = [
    f"{name} lacks scripts/{module}"
    for module in modules
    for name, text in lists.items()
    if f"scripts/{module}" not in text
]
print("\n".join(missing))
sys.exit(1 if missing or not modules else 0)
PY
  assert_success
}
