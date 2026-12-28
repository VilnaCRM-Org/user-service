#!/usr/bin/env bats
# bats file_tags=repository
# `make check-base-images`: every base and compose image must exist for amd64 and arm64.

load test_helper

setup() {
  _common_setup
  # A container engine that knows which images have one platform only.
  stub="${BATS_TEST_TMPDIR}/docker"
  cat >"${stub}" <<'STUB'
#!/bin/sh
[ "$1" = info ] && exit 0
for last; do :; done
echo "${last}" >>"${BATS_TEST_TMPDIR}/inspected"
case "${last}" in
  *single*) echo linux/amd64 ;;
  *missing*) exit 1 ;;
  *) printf 'linux/amd64\nlinux/arm64\n' ;;
esac
STUB
  chmod +x "${stub}"
  export DOCKER="${stub}"
}

teardown() {
  restore_planted
}

inspected() {
  sort "${BATS_TEST_TMPDIR}/inspected" | tr '\n' ' '
}

@test "make check-base-images accepts images of both platforms" {
  run make --no-print-directory check-base-images
  assert_success
}

@test "check-base-images skips stages and scratch and resolves ARG defaults" {
  cat >"${BATS_TEST_TMPDIR}/Dockerfile" <<'DOCKERFILE'
ARG BASE=example/base:1
FROM ${BASE} AS build
FROM --platform=$BUILDPLATFORM example/tool:1 AS tool
FROM build AS test
FROM scratch
DOCKERFILE
  run scripts/check-base-images.sh "${BATS_TEST_TMPDIR}/Dockerfile"
  assert_success
  assert_equal "$(inspected)" "example/base:1 example/tool:1 "
}

@test "check-base-images skips the images that compose builds" {
  cat >"${BATS_TEST_TMPDIR}/compose.yml" <<'COMPOSE'
services:
  app:
    image: ${APP_IMAGE:-service:prod}
    build: .
  database:
    image: postgres:${DB_VERSION:-19}-alpine # pinned by the major version
COMPOSE
  run scripts/check-base-images.sh "${BATS_TEST_TMPDIR}/compose.yml"
  assert_success
  assert_equal "$(inspected)" "postgres:19-alpine "
}

@test "the required multi-arch check fails when a leg or the change detection fails" {
  local script="${BATS_TEST_TMPDIR}/aggregate.sh"
  sed -n '/^  multi-arch:$/,$ { /run: |$/,$ { /run: |$/!p } }' .github/workflows/multi-arch.yml >"${script}"
  RESULTS='success success' run bash -e "${script}"
  assert_success
  RESULTS='success skipped' run bash -e "${script}"
  assert_success
  RESULTS='success failure' run bash -e "${script}"
  assert_failure
  RESULTS='cancelled skipped' run bash -e "${script}"
  assert_failure
  run grep -F 'needs: [changes, native-image]' .github/workflows/multi-arch.yml
  assert_success
}

@test "check-base-images names an image of a single platform" {
  echo 'FROM example/single:1' >"${BATS_TEST_TMPDIR}/Dockerfile"
  run scripts/check-base-images.sh "${BATS_TEST_TMPDIR}/Dockerfile"
  assert_failure 1
  assert_output --partial "example/single:1 has no linux/arm64"
}

@test "check-base-images fails on an image it cannot inspect" {
  echo 'FROM example/missing:1' >"${BATS_TEST_TMPDIR}/Dockerfile"
  run scripts/check-base-images.sh "${BATS_TEST_TMPDIR}/Dockerfile"
  assert_failure 2
}

@test "check-base-images fails when it finds no image" {
  echo '# empty' >"${BATS_TEST_TMPDIR}/Dockerfile"
  run scripts/check-base-images.sh "${BATS_TEST_TMPDIR}/Dockerfile"
  assert_failure 2
  assert_output --partial "no image found"
}
