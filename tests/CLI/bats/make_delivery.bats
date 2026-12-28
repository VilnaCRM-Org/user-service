#!/usr/bin/env bats
# Tests of the image contract: the Dockerfile and `make smoke-image`. The smoke tests need the production image,
# which the `load` group builds.

bats_require_minimum_version 1.8.0
load test_helper

# bats file_tags=load

setup() {
  _common_setup
}

teardown() {
  restore_planted
}

smoke_resources() {
  docker ps --all --quiet --filter 'name=smoke-image-'
  docker network ls --quiet --filter 'name=smoke-image-'
}

@test "the Dockerfile ends with the prod stage and names no architecture" {
  run bash -c "grep -E '^FROM ' Dockerfile | tail -n 1"
  assert_output --regexp ' AS prod$'
  run grep -n -E -e '--platform|uname|TARGETARCH|BUILDPLATFORM' Dockerfile
  assert_failure 1
}

@test "smoke-image starts the hardened image, checks both probes and removes what it started" {
  require_docker
  run make --no-print-directory build-prod-image
  assert_success
  run make --no-print-directory smoke-image
  assert_success
  assert_line 'ok   the image runs as user 65532:65532'
  assert_line --regexp '^ok   architecture linux/(amd64|arm64)$'
  assert_line 'ok   /ping answers pong'
  assert_line 'ok   /api/health answers 204'
  assert_line 'ok   /metrics answers 200 on the management port'
  run smoke_resources
  assert_output ''
}

@test "smoke-image refuses an image that runs as root and names the user" {
  require_docker
  run make --no-print-directory build-prod-image
  assert_success
  local image
  image="$(printf 'FROM %s\nUSER 0\n' "$(make_delivery_image)" | docker build --quiet -)"
  run make --no-print-directory smoke-image "IMAGE=${image}"
  docker rmi --force "${image}" >/dev/null
  assert_failure
  assert_output --partial "FAIL the image must run as uid 65532, its user is '0'"
}

@test "smoke-image without an image prints the usage and exits 2" {
  run scripts/smoke-image.sh ''
  assert_failure 2
  assert_output --partial 'Usage: smoke-image.sh <image>'
}

# The name of the image that build-prod-image writes.
make_delivery_image() {
  make --no-print-directory --silent -f Makefile -f - print-image <<'MAKEFILE'
.RECIPEPREFIX = >
print-image:
> @printf '%s' "$(APP_IMAGE)"
MAKEFILE
}
