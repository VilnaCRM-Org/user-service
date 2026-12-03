#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

setup() {
  mkdir -p var
  fixture_dir="$(mktemp -d var/bats-workflows.XXXXXX)"
}

teardown() {
  rm -rf "$fixture_dir"
}

write_workflow() {
  cat > "$fixture_dir/workflow.yml"
}

@test "make help includes check-workflow-secret-isolation target" {
  run make help
  assert_success
  assert_output --partial "check-workflow-secret-isolation"
}

@test "workflow secret isolation check passes on the repository workflows" {
  run make check-workflow-secret-isolation
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a privileged job runs make" {
  write_workflow <<'YAML'
name: bad
on:
  pull_request:
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - id: token
        uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: make start
YAML

  run make check-workflow-secret-isolation WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:push: privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when checkout keeps credentials" {
  write_workflow <<'YAML'
name: bad
on:
  pull_request:
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - id: token
        uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          token: ${{ steps.token.outputs.token }}
YAML

  run make check-workflow-secret-isolation WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "actions/checkout without persist-credentials: false"
}

@test "workflow secret isolation check fails when a secret is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: bad
on:
  pull_request:
jobs:
  sign:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "GPG_PASSPHRASE=${{ secrets.GPG_PASSPHRASE }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check passes on a correctly split workflow" {
  write_workflow <<'YAML'
name: good
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: make start
  push:
    runs-on: ubuntu-latest
    needs: build
    steps:
      - id: token
        uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: git apply "$RUNNER_TEMP/fixes.patch"
YAML

  run make check-workflow-secret-isolation WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}
