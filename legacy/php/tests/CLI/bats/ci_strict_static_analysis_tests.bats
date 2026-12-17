#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

# CI must validate the committed code strictly (#446): no auto-fix before scoring,
# PHP CS Fixer in dry-run mode, and strict composer validation.

@test "phpinsights-ci recipe never uses --fix" {
  run make -n phpinsights-ci
  assert_success
  assert_output --partial "phpinsights"
  assert_output --partial "--config-path=phpinsights-tests.php"
  refute_output --partial "--fix"
}

@test "local phpinsights target still applies --fix" {
  run make -n phpinsights
  assert_success
  assert_output --partial "--fix"
}

@test "phpcsfixer-check recipe is a dry run with diff and keeps the shared fixer options" {
  run make -n phpcsfixer-check
  assert_success
  assert_output --partial "php-cs-fixer fix"
  assert_output --partial "--allow-risky=yes"
  assert_output --partial "--config .php-cs-fixer.dist.php"
  assert_output --partial "--dry-run"
  assert_output --partial "--diff"
}

@test "phpcsfixer-check only checks the PHP files tracked by git" {
  run make -n phpcsfixer-check
  assert_success
  assert_output --partial "--path-mode=intersection"
  assert_output --partial "git ls-files -- '*.php'"
  refute_output --partial "ls-files -om"
  refute_output --partial "--others"
}

@test "phpcsfixer-check gets only tracked PHP paths in CI mode" {
  CI=1 run make -n phpcsfixer-check
  assert_success
  assert_output --partial "--path-mode=intersection \$(git ls-files -- '*.php')"
  refute_output --partial "ls-files -om"
}

@test "composer-validate recipe is strict" {
  run make -n composer-validate
  assert_success
  assert_output --partial "validate --strict"
}

@test "phpinsights workflow runs the strict targets" {
  run grep -E "run: make (phpinsights-ci|phpcsfixer-check)$" .github/workflows/phpinsights.yml
  assert_success
  assert_line --partial "make phpinsights-ci"
  assert_line --partial "make phpcsfixer-check"
  run grep -E "run: make phpinsights$" .github/workflows/phpinsights.yml
  assert_failure
}

@test "symfony workflow validates composer strictly" {
  run grep -E "run: composer validate --strict$" .github/workflows/symfony.yml
  assert_success
}
