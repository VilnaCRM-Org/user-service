#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

@test "make help includes validate-configuration target" {
  run make help
  assert_success
  assert_output --partial "validate-configuration"
}

@test "make validate-configuration command executes" {
  run make validate-configuration
  assert_success
  assert_output --partial "Configuration Validation"
  assert_output --partial "[OK]"
}

@test "make validate-configuration fails when locked config file is modified" {
  backup_file="$(mktemp)"
  cp -a psalm.xml "$backup_file"

  echo "<!-- bats: temporary config drift check -->" >> psalm.xml

  run make validate-configuration

  mv "$backup_file" psalm.xml

  assert_failure
  assert_output --partial "Modification of locked configuration file is not allowed: psalm.xml"
}

setup_temp_repo() {
  TEMP_REPO="$(mktemp -d)"
  mkdir -p "$TEMP_REPO/scripts"
  cp scripts/validate-configuration.sh "$TEMP_REPO/scripts/"

  for dir in src/Shared/Application src/Shared/Domain src/Shared/Infrastructure \
    config/packages config/doctrine tests/Unit tests/Integration tests/Behat; do
    mkdir -p "$TEMP_REPO/$dir"
    touch "$TEMP_REPO/$dir/.gitkeep"
  done

  echo "base" > "$TEMP_REPO/psalm.xml"
  git -C "$TEMP_REPO" init -q -b main
  git -C "$TEMP_REPO" config user.email "bats@example.com"
  git -C "$TEMP_REPO" config user.name "Bats"
  git -C "$TEMP_REPO" add -A
  git -C "$TEMP_REPO" commit -q -m "base"
  git -C "$TEMP_REPO" checkout -q -b feature
}

commit_all() {
  git -C "$TEMP_REPO" add -A
  git -C "$TEMP_REPO" commit -q -m "change"
}

@test "validate-configuration passes when a locked config file is newly introduced" {
  setup_temp_repo
  echo "coverage: {}" > "$TEMP_REPO/codecov.yml"
  commit_all

  run "$TEMP_REPO/scripts/validate-configuration.sh"

  rm -rf "$TEMP_REPO"
  assert_success
  refute_output --partial "Modification of locked configuration file"
}

@test "validate-configuration fails when an existing locked config file is modified and committed" {
  setup_temp_repo
  echo "changed" >> "$TEMP_REPO/psalm.xml"
  commit_all

  run "$TEMP_REPO/scripts/validate-configuration.sh"

  rm -rf "$TEMP_REPO"
  assert_failure
  assert_output --partial "Modification of locked configuration file is not allowed: psalm.xml"
}

@test "validate-configuration fails when an existing locked config file is deleted" {
  setup_temp_repo
  git -C "$TEMP_REPO" rm -q psalm.xml
  commit_all

  run "$TEMP_REPO/scripts/validate-configuration.sh"

  rm -rf "$TEMP_REPO"
  assert_failure
  assert_output --partial "Modification of locked configuration file is not allowed: psalm.xml"
}

@test "validate-configuration fails on an uncommitted change to an existing locked config file" {
  setup_temp_repo
  echo "changed" >> "$TEMP_REPO/psalm.xml"

  run "$TEMP_REPO/scripts/validate-configuration.sh"

  rm -rf "$TEMP_REPO"
  assert_failure
  assert_output --partial "Modification of locked configuration file is not allowed: psalm.xml"
}
