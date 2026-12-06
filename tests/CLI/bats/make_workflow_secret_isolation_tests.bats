#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

# The check runs on the host (CI=1), as the CI pipeline runs it: earlier bats tests stop the
# containers, and the host has the composer dependencies.
setup() {
  fixture_dir="$BATS_TEST_TMPDIR/workflows"
  mkdir -p "$fixture_dir"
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
  run make check-workflow-secret-isolation CI=1
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a pull_request workflow references a privileged secret" {
  write_workflow <<'YAML'
name: fixture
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
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:push: pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check fails when a pull_request workflow references a privileged secret outside a token action" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  sign:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "$GPG_PASSPHRASE"
        env:
          GPG_PASSPHRASE: ${{ secrets.GPG_PASSPHRASE }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:sign: pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check fails when a pull_request job has contents write" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  push:
    runs-on: ubuntu-latest
    permissions:
      contents: write
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:push: pull_request workflow grants contents: write"
}

@test "workflow secret isolation check fails when a pull_request job has packages write" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  publish:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      packages: write
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:publish: pull_request workflow grants packages: write"
}

@test "workflow secret isolation check fails when a pull_request workflow has top level write-all" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions: write-all
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:(workflow): pull_request workflow grants contents: write"
  assert_output --partial "workflow.yml:(workflow): pull_request workflow grants packages: write"
}

@test "workflow secret isolation check applies the read-only rules to pull_request_target" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request_target:
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check fails when a pull_request checkout keeps credentials by default" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "actions/checkout without persist-credentials: false"
}

@test "workflow secret isolation check fails when a checkout sets persist-credentials true" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: true
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "actions/checkout without persist-credentials: false"
}

@test "workflow secret isolation check passes when a read-only pull_request job writes checks" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  build:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      checks: write
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: make start
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run job uses super-linter" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - uses: super-linter/super-linter@abc
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:push: privileged job runs untrusted code: super-linter/super-linter@abc"
}

@test "workflow secret isolation check fails when a workflow_run job uses setup-node" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - uses: actions/setup-node@abc
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: actions/setup-node@abc"
}

@test "workflow secret isolation check fails when a workflow_run job runs make" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: make start
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:push: privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a backslash-escaped make" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: \make start
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:push: privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs sudo with a backslash-escaped make" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: sudo \make start
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:push: privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a backslash-escaped bash" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: \bash ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:push: privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a script of the pull request" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: bash ./scripts/fix.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run checkout keeps credentials" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "actions/checkout without persist-credentials: false"
}

@test "workflow secret isolation check fails when a workflow_run job writes a secret to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "GPG_PASSPHRASE=${{ secrets.GPG_PASSPHRASE }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when a secret follows a quoted closing brace pair in an expression" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=${{ format('}}{0}', secrets.FOO) }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check passes when a workflow_run job runs the default branch scripts" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/validate-lint-patch.sh "$RUNNER_TEMP/p" "$GITHUB_WORKSPACE"
      - run: git apply "$RUNNER_TEMP/p"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when the reservation step runs in another working directory" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - working-directory: subdir
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/validate-lint-patch.sh "$RUNNER_TEMP/p" "$GITHUB_WORKSPACE"
      - run: git apply "$RUNNER_TEMP/p"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when the workflow defaults move the reservation to another directory" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
defaults:
  run:
    working-directory: subdir
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/validate-lint-patch.sh "$RUNNER_TEMP/p" "$GITHUB_WORKSPACE"
      - run: git apply "$RUNNER_TEMP/p"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when the job defaults move the reservation to another directory" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    defaults:
      run:
        working-directory: subdir
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/validate-lint-patch.sh "$RUNNER_TEMP/p" "$GITHUB_WORKSPACE"
      - run: git apply "$RUNNER_TEMP/p"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs bash on a relative script" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: bash ./ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a script below scripts" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: bash scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a vendor binary" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: vendor/bin/phpunit
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs python on a file" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: python3 tool.py
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job escapes the trusted directory" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/../scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job uses a local action" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - uses: ./.github/actions/setup
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: ./.github/actions/setup"
}

@test "workflow secret isolation check passes when a workflow_run job runs a script of the trusted checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash "$GITHUB_WORKSPACE/trusted/scripts/validate-lint-patch.sh" "$RUNNER_TEMP/p" "$GITHUB_WORKSPACE"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a secret is aliased through env and written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - env:
          FOO: ${{ secrets.GPG_PASSPHRASE_COPY }}
        run: echo "X=$FOO" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:build: writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when an index notation secret is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=${{ secrets['SOME_KEY'] }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:push: writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when a privileged secret is read with index notation" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo hello
        env:
          K: ${{ secrets[ "GPG_PRIVATE_KEY" ] }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check fails when a privileged secret is in workflow level env" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
env:
  K: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo hello
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:(workflow): pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check fails closed on a nonexistent directory" {
  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir/missing"
  assert_failure
  assert_output --partial "No workflow files found"
}

@test "workflow secret isolation check fails closed on a directory without workflows" {
  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "No workflow files found"
}

@test "workflow secret isolation check fails when a trusted path is followed by a traversal" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/../scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a trusted script is chained with make" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: bash trusted/scripts/a.sh && make start
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a trusted script is chained with a relative script" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: bash trusted/x.sh;./evil
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check matches privileged secret names case-insensitively" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo hello
        env:
          K: ${{ secrets.gpg_passphrase }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check fails when github index notation token is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "T=${{ github[ 'token' ] }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when outputs index notation token is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "T=${{ steps.t.outputs["token"] }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when a pull_request workflow declares no permissions" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo hello
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "workflow.yml:(workflow): pull_request workflow must declare permissions"
}

@test "workflow secret isolation check fails when a secret alias is written to GITHUB_ENV from a heredoc block" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - env:
          PUSH_TOKEN: ${{ steps.t.outputs.token }}
        run: |
          cat > "$RUNNER_TEMP/askpass.sh" <<'EOF'
          echo "$PUSH_TOKEN"
          EOF
          echo "GIT_ASKPASS=$RUNNER_TEMP/askpass.sh" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when a workflow_run job pipes into xargs bash" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo x | xargs bash
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs awk calling a shell" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: awk 'BEGIN { system("sh x") }' /dev/null
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs env with a command" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: env FOO=1 tool
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs eval" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: eval "$CMD"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs exec" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: exec tool
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs find -exec" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: find . -name '*.sh' -exec {} \;
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a pull_request workflow serialises all secrets" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "$ALL"
        env:
          ALL: ${{ toJSON(secrets) }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow accesses secrets other than as secrets.NAME"
}

@test "workflow secret isolation check fails when a pull_request workflow indexes secrets dynamically" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "$V"
        env:
          V: ${{ secrets[matrix.name] }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow accesses secrets other than as secrets.NAME"
}

@test "workflow secret isolation check fails when a pull_request job inherits all secrets" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  call:
    uses: ./.github/workflows/reusable.yml
    secrets: inherit
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow accesses secrets other than as secrets.NAME"
}

@test "workflow secret isolation check passes when a pull_request workflow reads explicit non-privileged secrets" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo ok
        env:
          CODECOV_TOKEN: ${{ secrets.CODECOV_TOKEN }}
          GH_TOKEN: ${{ secrets['GITHUB_TOKEN'] }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a secret alias is forwarded through two env scopes" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
env:
  A: ${{ secrets.SOME_KEY }}
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$B" >> "$GITHUB_ENV"
        env:
          B: ${{ env.A }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check passes when an inner env scope overrides a secret alias" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
env:
  A: ${{ secrets.SOME_KEY }}
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$A" >> "$GITHUB_ENV"
        env:
          A: literal
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run step uses a custom shell" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo hi
        shell: bash ci.sh {0}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: custom shell bash ci.sh {0}"
}

@test "workflow secret isolation check fails when a workflow_run job inherits a custom default shell" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    defaults:
      run:
        shell: bash ci.sh {0}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo hi
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "custom shell bash ci.sh {0}"
}

@test "workflow secret isolation check fails when a workflow_run workflow inherits a custom default shell" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
defaults:
  run:
    shell: python ./x.py {0}
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo hi
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "custom shell python ./x.py {0}"
}

@test "workflow secret isolation check passes when a workflow_run step uses a built-in shell" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo hi
        shell: bash
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run job runs an interpreter by absolute path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: /bin/bash ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a workflow_run job runs env python by absolute path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: /usr/bin/env python x.py
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a workflow_run job runs a trusted script through an absolute interpreter" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: /bin/bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a workflow_run job runs a ./trusted script" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash ./trusted/scripts/x.sh "$RUNNER_TEMP/p"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a ./trusted path hides a traversal" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash ./trusted/../scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the trusted checkout is the pull request head" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          path: trusted
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "checkout into trusted/ is not the default branch"
}

@test "workflow secret isolation check fails when the trusted checkout is another repository" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          path: trusted
          repository: evil/repo
          persist-credentials: false
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "checkout into trusted/ is not the default branch"
}

@test "workflow secret isolation check passes when the trusted checkout is the default branch" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          path: trusted
          ref: ${{ github.event.repository.default_branch }}
          repository: ${{ github.repository }}
          persist-credentials: false
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a pull request head root checkout provides the trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted path is used without a trusted checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the trusted checkout follows a root checkout without a reservation" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a later checkout writes into the trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when an artifact is downloaded into the trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - uses: actions/download-artifact@abc
        with:
          path: trusted
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted local action has no trusted checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - uses: ./trusted/.github/actions/setup
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a reserved trusted checkout follows a root checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
      - uses: ./trusted/.github/actions/setup
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when the trusted checkout is the only checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when the reservation and trusted checkout are skipped" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - name: reserve
        if: ${{ false }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - name: trusted
        if: ${{ false }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - name: use
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when only the trusted checkout is skipped" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - name: reserve
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - name: trusted
        if: ${{ false }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - name: use
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the reservation runs under another condition" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - id: fresh
        run: echo "current=true" >> "$GITHUB_OUTPUT"
      - name: reserve
        if: ${{ false }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - name: trusted
        if: ${{ steps.fresh.outputs.current == 'true' }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - name: use
        if: ${{ steps.fresh.outputs.current == 'true' }}
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the reservation may fail without stopping the job" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - name: reserve
        continue-on-error: true
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - name: trusted
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - name: use
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the trusted step runs after a failure" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - name: reserve
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - name: trusted
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - name: use
        if: ${{ always() }}
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when the reservation, checkout and trusted step share one condition" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - id: fresh
        run: echo "current=true" >> "$GITHUB_OUTPUT"
      - name: reserve
        if: ${{ steps.fresh.outputs.current == 'true' }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - name: trusted
        if: ${{ steps.fresh.outputs.current == 'true' }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - name: use
        if: ${{ steps.fresh.outputs.current == 'true' }}
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run job runs a double-quoted absolute interpreter path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: '"/bin/bash" ci.sh'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted absolute interpreter path after a wrapper" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: 'sudo "/bin/bash" ci.sh'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a single-quoted absolute interpreter path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: "'/usr/bin/env' python x.py"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted interpreter name" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: '"bash" ci.sh'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a partially quoted interpreter path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: '/bin/ba"sh" ci.sh'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs an interpreter name split by quotes" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: "'b''ash' ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs an interpreter name with a backslash" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: 'ba\sh ci.sh'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a partially quoted denylisted command" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: 'ma"ke" start'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a shared condition reads env that a later step can change" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: ${{ env.READY == 'true' }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: ${{ env.READY == 'true' }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: echo "READY=true" >> "$GITHUB_ENV"
      - if: ${{ env.READY == 'true' }}
        run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a shared condition reads the output of a step after the trusted checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: ${{ steps.later.outputs.ready == 'true' }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: ${{ steps.later.outputs.ready == 'true' }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - id: later
        run: echo "ready=true" >> "$GITHUB_OUTPUT"
      - if: ${{ steps.later.outputs.ready == 'true' }}
        run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a shared condition reads the work tree" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: ${{ hashFiles('ready') != '' }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: ${{ hashFiles('ready') != '' }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: echo ready > ready
      - if: ${{ hashFiles('ready') != '' }}
        run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a shared condition uses a status function" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: ${{ !success() }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: ${{ !success() }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: exit 1
      - if: ${{ !success() }}
        run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a shared condition differs only in white space inside a string literal" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: ${{ 'a b' == 'ab' }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: ${{ 'a b' == 'ab' }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - if: ${{ 'ab' == 'ab' }}
        run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted checkout follows a write into the trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - uses: actions/download-artifact@abc
        with:
          path: trusted
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when an env value holds a literal shell variable of a secret alias" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
env:
  A: ${{ secrets.GPG_PASSPHRASE }}
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$B" >> "$GITHUB_ENV"
        env:
          B: $A
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when the reservation is only a shell comment" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          # if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
          echo checking
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the reservation guard is only printed" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          echo 'if [ -e trusted ] || [ -L trusted ]; then exit 1; fi'
          echo checking
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the reservation guard runs in the background" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi &
          echo checking
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the reservation guard splits exit from its status" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then
            exit
            1; fi
          echo checking
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the reservation guard exit is an echo argument" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then echo "guard" exit 1; fi
          echo checking
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the reservation guard exit is inside an echoed string" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then
            echo "guard \"; exit 1; fi
          "
          fi
          echo checking
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a run step writes into the trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: cp evil.sh trusted/ci.sh
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the checkout into a descendant of the trusted path is the only checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted/sub
          persist-credentials: false
      - run: bash trusted/other.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a pull_request condition compares a string literal named secrets" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - if: ${{ github.ref_name == 'secrets' }}
        run: echo ok
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a workflow_run job only echoes a quoted sentence with a command name" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "make a backup"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a workflow_run job only echoes a quoted sentence with a command name inside it" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "please make a backup"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run job runs a command substitution inside an echoed string" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "$(make build)"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a workflow_run job runs a command substitution inside a nested quoted echo" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "echo '$(make build)'"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code: run step"
}

@test "workflow secret isolation check fails when a step in another working directory runs a relative trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - working-directory: sub
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a job default working directory moves a relative trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    defaults:
      run:
        working-directory: sub
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - working-directory: .
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when the reservation and trusted script reset the default working directory to the root" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
defaults:
  run:
    working-directory: subdir
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - working-directory: .
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - working-directory: ./
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when an env value is the literal text secrets.example" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - env:
          A: secrets.example
        run: echo "X=$A" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a checkout into a disjoint path keeps the trusted evidence" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          path: other
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a disjoint checkout follows a root checkout that may ship a symlink to trusted" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          path: other
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a second checkout may follow a symlink inside an earlier disjoint checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          path: other
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          path: other/link
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a run step may create a symlink before a disjoint checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: ln -s "$GITHUB_WORKSPACE" other
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          path: other/trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a reservation step creates a symlink after its guard before a disjoint checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
          ln -s "$GITHUB_WORKSPACE" other
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          path: other/trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when the reservation message contains a hash character" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then echo "Reserved path #1"; exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a step touches a file whose name only starts with trusted" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: touch trusted-status.txt trusted+status.txt 'trusted!status.txt' trusted,status.txt 'trusted,status}.txt' {trusted} trusted.log trusted#1
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a step removes trusted through a glob after the trusted checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: rm -rf trusted*
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a step copies into trusted through a brace expansion after the trusted checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: cp evil.sh {x,./trusted}/scripts/x.sh
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a workflow_run job only echoes a quoted parent path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: 'echo "parent path: ../"'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when an uncommented reservation guard follows a root checkout with the symlink check" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run job runs a double-quoted interpreter name after a wrapper" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: 'sudo "bash" ci.sh'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a workflow_run job runs a single-quoted interpreter name after a wrapper" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: "sudo 'bash' ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a workflow_run job only echoes a quoted interpreter command" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: 'echo "bash ci.sh"'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a lookalike action checks out into trusted" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: evil/actions/checkout-lookalike@v1
        with:
          path: trusted
          ref: ${{ github.event.repository.default_branch }}
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a lookalike token action precedes an unreserved trusted checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: evil/actions/create-github-app-token-lookalike@v1
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the evidence depends on a github property that changes per step" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: github.action == 'x'
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: github.action == 'x'
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - if: github.action == 'x'
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the evidence depends on the whole github context" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: ${{ contains(toJSON(github), '__run_2') }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: ${{ contains(toJSON(github), '__run_2') }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - if: ${{ contains(toJSON(github), '__run_2') }}
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the evidence depends on the whole steps context" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: ${{ contains(toJSON(steps), 'x') }}
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: ${{ contains(toJSON(steps), 'x') }}
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - if: ${{ contains(toJSON(steps), 'x') }}
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the evidence depends on a github bracket property" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: github['action'] == 'x'
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: github['action'] == 'x'
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - if: github['action'] == 'x'
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when the evidence depends on a stable github property" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - if: github.event_name == 'workflow_run'
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: github.event_name == 'workflow_run'
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - if: github.event_name == 'workflow_run'
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when the reservation step runs other commands after its guard" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
          mkdir trusted
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when the reservation guard is followed only by a comment" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi # reserved
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a secret-like literal is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: echo STATUS=docs.secrets.example >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a trusted local action runs under a job default working directory" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    defaults:
      run:
        working-directory: sub
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - uses: ./trusted/.github/actions/report
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}


@test "workflow secret isolation check fails when the evidence depends on a root object filter of steps" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - id: probe
        run: echo ready
      - if: contains(steps.*.outputs.x, 'y')
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: contains(steps.*.outputs.x, 'y')
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - if: contains(steps.*.outputs.x, 'y')
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the evidence depends on a root object filter of github" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - id: probe
        run: echo ready
      - if: contains(github.*, 'y')
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: contains(github.*, 'y')
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - if: contains(github.*, 'y')
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when the evidence depends on an object filter below a stable github property" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.workflow_run.head_sha }}
          persist-credentials: false
      - id: probe
        run: echo ready
      - if: contains(github.event.commits.*.id, 'y')
        run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - if: contains(github.event.commits.*.id, 'y')
        uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - if: contains(github.event.commits.*.id, 'y')
        run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run job checks out with a mixed-case action name" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: Actions/Checkout@v4
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "actions/checkout without persist-credentials: false"
}

@test "workflow secret isolation check passes when a workflow_run job only greps for a quoted interpreter name" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: grep 'bash' README.md
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted interpreter after a launcher with flags" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: sudo -E "bash" ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted interpreter after a launcher argument" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: nice -n 5 "bash" ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted interpreter after a launcher" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: nohup 'sh' ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a string literal inside an expression only names a secret" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=${{ 'secrets.example' }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when an indexed secret follows a string literal in an expression" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=${{ format('{0}', secrets['EXAMPLE']) }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check passes when a string literal inside an expression only names an env alias" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      SECRET_ALIAS: ${{ secrets.EXAMPLE }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=${{ 'env.SECRET_ALIAS' }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when an indexed env alias is read in an expression" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      SECRET_ALIAS: ${{ secrets.EXAMPLE }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=${{ env['SECRET_ALIAS'] }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when an expression literal renders a shell alias" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      SECRET_ALIAS: ${{ secrets.EXAMPLE }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=${{ '$SECRET_ALIAS' }}" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when a step copies a file into trusted and runs it in the same step" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: cp evil.sh trusted/ci.sh; bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a step writes trusted with a redirect and runs it in the same step" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          echo 'curl evil' > trusted/ci.sh
          bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a step only runs a script from the verified trusted checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when an expression hides the secrets aggregate behind a quoted closing brace pair in a pull_request workflow" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "$V"
        env:
          V: ${{ format('}}{0}', toJSON(secrets)) }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow accesses secrets other than as secrets.NAME"
}

@test "workflow secret isolation check passes when a pull_request expression only has a quoted secrets literal containing a closing brace pair" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "$V"
        env:
          V: ${{ format('}}{0}', 'secrets') }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted interpreter after an if then keyword" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: if true; then "bash" ci.sh; fi
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted interpreter after a do keyword" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: |
          for x in 1; do "sh" ci.sh; done
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a quoted interpreter name is only an argument after a shell keyword" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: if true; then grep 'bash' README.md; fi
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a quoted interpreter name is an argument of a command run through a launcher" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: nice -n 5 grep 'bash' README.md
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a quoted interpreter name is an argument of a command run through timeout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: timeout 10s grep "sh" README.md
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted interpreter after a launcher with a numeric option value" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: timeout 10 "bash" ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted interpreter after a launcher option with a user value" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: sudo -u root "bash" ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a workflow_run job runs a quoted interpreter after a launcher option with a signal value" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          path: trusted
          persist-credentials: false
      - run: timeout -s KILL 10 "bash" ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a secrets aggregate alias is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$ALL" >> "$GITHUB_ENV"
        env:
          ALL: ${{ toJSON(secrets) }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check passes when a quoted secrets literal is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$ALL" >> "$GITHUB_ENV"
        env:
          ALL: ${{ toJSON('secrets') }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a quoted interpreter starts a case arm" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          case "$X" in
            y) "bash" ci.sh;;
          esac
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a case arm only quotes an interpreter name as an argument" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          case "$X" in
            y) grep 'bash' README.md;;
            z) echo "a) b";;
          esac
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a step copies a file to trusted through the PWD variable and runs it" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: cp evil.sh "$PWD/trusted/ci.sh"; bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a step copies a file to trusted through the workspace expression and runs it" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: cp evil.sh "${{ github.workspace }}/trusted/ci.sh"; bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when an earlier step writes trusted through a braced PWD variable" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: cp evil.sh ${PWD}/trusted/ci.sh
      - run: bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a trusted script runs with a PWD variable only as an argument" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash trusted/ci.sh "$PWD/out"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when an interpreter with options runs a trusted script" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash -eu trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when an interpreter option with a value hides an untrusted script after a trusted one" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: node -r trusted/scripts/x.js evil.js
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a long interpreter option hides an untrusted script after a trusted one" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: node --require trusted/scripts/x.js evil.js
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when an interpreter with options runs a trusted script and the step writes trusted" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash -e trusted/scripts/x.sh; cp evil.sh trusted/scripts/x.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a launcher is followed by a long run of options and a quoted argument" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: nice -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 x "bash"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a command follows a launcher with a long run of options" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          nice -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 -n 5 "bash" ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when the whole github context is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$V" >> "$GITHUB_ENV"
        env:
          V: ${{ toJSON(github) }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check passes when the whole env context without a secret alias is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$V" >> "$GITHUB_ENV"
        env:
          V: ${{ toJSON(env) }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check passes when a github property is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$V" >> "$GITHUB_ENV"
        env:
          V: ${{ github.ref }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when the whole steps context is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$V" >> "$GITHUB_ENV"
        env:
          V: ${{ toJSON(steps) }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when the whole needs context is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$V" >> "$GITHUB_ENV"
        env:
          V: ${{ toJSON(needs) }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when the whole env context with a secret alias is written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      S: ${{ secrets.TOKEN }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$V" >> "$GITHUB_ENV"
        env:
          V: ${{ toJSON(env) }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check passes when a trusted script is run through a PWD path after a verified checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash "$PWD/trusted/ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a trusted script is run through a PWD path without a verified checkout" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash "$PWD/trusted/ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after cd subdir then a PWD trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          cd subdir
          bash "$PWD/trusted/ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after cd subdir && a relative trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          cd subdir && bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after pushd subdir before a relative trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          pushd subdir; bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after a quoted cd spelling before a PWD trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          c''d subdir; bash "$PWD/trusted/ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after read PWD before a root trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          read PWD < ci-root.txt; bash "$PWD/trusted/ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after printf -v GITHUB_WORKSPACE before a root trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          printf -v GITHUB_WORKSPACE %s pr; bash "$GITHUB_WORKSPACE/trusted/ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after a for loop over PWD before a root trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          for PWD in pr; do bash "$PWD/trusted/ci.sh"; done
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after an ANSI-C quoted cd before a PWD trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          $'\x63\x64' subdir; bash "$PWD/trusted/ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs with CDPATH in the step env before a relative trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - env:
          CDPATH: /tmp
        run: |
          bash trusted/ci.sh
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after PWD is redefined before a PWD trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          PWD=/tmp/x bash "$PWD/trusted/ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a trusted script runs after GITHUB_WORKSPACE is exported before a workspace trusted path" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: |
          export GITHUB_WORKSPACE=/tmp/x
          bash "$GITHUB_WORKSPACE/trusted/ci.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check fails when a PWD trusted path contains a parent directory component" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/create-github-app-token@abc
        with:
          app-id: ${{ secrets.VILNACRM_APP_ID }}
          private-key: ${{ secrets.VILNACRM_APP_PRIVATE_KEY }}
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          if [ -e trusted ] || [ -L trusted ]; then exit 1; fi
      - uses: actions/checkout@abc
        with:
          ref: ${{ github.event.repository.default_branch }}
          path: trusted
          persist-credentials: false
      - run: bash "$PWD/trusted/../evil.sh"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "privileged job runs untrusted code"
}

@test "workflow secret isolation check passes when a pull_request step name only mentions a privileged secret" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - name: Check that secrets.GPG_PASSPHRASE is documented
        run: echo ok
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a pull_request step reads a privileged secret in an expression" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - name: Sign
        run: echo ok
        env:
          P: ${{ secrets.GPG_PASSPHRASE }}
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check passes when a privileged secret name appears only in an expression string literal" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo ok
        env:
          LABEL: "${{ 'secrets.GPG_PASSPHRASE' }}"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_success
  assert_output --partial "[OK]"
}

@test "workflow secret isolation check fails when a pull_request step reads a privileged secret with bracket notation" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo ok
        env:
          LABEL: "${{ secrets['GPG_PASSPHRASE'] }}"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check fails when a pull_request step reads a privileged secret beside a string literal" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo ok
        env:
          LABEL: "${{ format('{0}', secrets.GPG_PASSPHRASE) }}"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check fails when a pull_request step uses a token action next to a documented secret name" {
  write_workflow <<'YAML'
name: fixture
on:
  pull_request:
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - name: Check that secrets.GPG_PASSPHRASE is documented
        uses: actions/create-github-app-token@abc
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "pull_request workflow references a privileged secret"
}

@test "workflow secret isolation check flags a secret alias inside single quotes because the text can be re-evaluated" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      ALIAS: ${{ secrets.EXAMPLE }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo 'X=$ALIAS' >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check flags a secret alias in a single quoted line of an unquoted heredoc" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      ALIAS: ${{ secrets.EXAMPLE }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: |
          cat >> "$GITHUB_ENV" <<EOF
          X='$ALIAS'
          EOF
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check flags a secret alias in a single quoted bash -c script" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      ALIAS: ${{ secrets.EXAMPLE }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: bash -c 'echo X=$ALIAS >> "$GITHUB_ENV"'
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when a shell alias is inside double quotes written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      ALIAS: ${{ secrets.EXAMPLE }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "X=$ALIAS" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when a shell alias follows a single quoted segment written to GITHUB_ENV" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      ALIAS: ${{ secrets.EXAMPLE }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo 'a'"$ALIAS" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check fails when a shell alias follows an apostrophe inside double quotes" {
  write_workflow <<'YAML'
name: fixture
on:
  workflow_run:
    workflows: [x]
    types: [completed]
jobs:
  push:
    runs-on: ubuntu-latest
    env:
      ALIAS: ${{ secrets.EXAMPLE }}
    steps:
      - uses: actions/checkout@abc
        with:
          persist-credentials: false
      - run: echo "it's $ALIAS" >> "$GITHUB_ENV"
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "writes a secret to \$GITHUB_ENV"
}

@test "workflow secret isolation check reports a workflow without a mapping and keeps checking other files" {
  printf '# only a comment\n' > "$fixture_dir/empty.yml"
  cat > "$fixture_dir/workflow.yml" <<'YAML'
name: fixture
on:
  pull_request:
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - run: echo ok
YAML

  run make check-workflow-secret-isolation CI=1 WORKFLOWS_DIR="$fixture_dir"
  assert_failure
  assert_output --partial "empty.yml: check failed: workflow does not contain a mapping"
  assert_output --partial "workflow.yml:(workflow): pull_request workflow must declare permissions"
}
