#!/usr/bin/env bats
# bats file_tags=repository
# `make validate-chart` and scripts/check-thin-chart.sh. The passing run is the gate itself; here each
# rule fails on a copy of the chart that breaks it, without a registry or a container.

load test_helper

setup() {
  _common_setup
  chart="${BATS_TEST_TMPDIR}/chart"
  cp -R deploy/chart "${chart}"
  name="$(sed -n 's/^name: //p' "${chart}/Chart.yaml")"
  export SERVICE_REPOSITORY="${name}"
  unset VILNA_SERVICE_CHART_DIR CI
  # A container engine whose `helm pull` reports the digest of the variable PULLED_DIGEST.
  stub="${BATS_TEST_TMPDIR}/docker"
  cat >"${stub}" <<'STUB'
#!/bin/sh
# The first run also pulls the image of Helm, and the engine reports the digest of that image.
echo "Digest: sha256:$(printf '2%.0s' $(seq 1 64))"
echo "Pulled: ghcr.io/vilnacrm-org/charts/vilna-service"
echo "Digest: ${PULLED_DIGEST:?}"
STUB
  chmod +x "${stub}"
}

teardown() {
  restore_planted
}

validate() {
  DOCKER="${stub}" run scripts/validate-chart.sh "${chart}"
}

@test "validate-chart refuses a chart name that is not the repository name" {
  SERVICE_REPOSITORY=another-service validate
  assert_failure 1
  assert_output --partial "differs from the repository name 'another-service'"
}

@test "validate-chart takes the repository name from GITHUB_REPOSITORY" {
  unset SERVICE_REPOSITORY
  GITHUB_REPOSITORY=Some-Org/Another-Service validate
  assert_failure 1
  assert_output --partial "differs from the repository name 'another-service'"
}

@test "validate-chart takes the repository name from the remote origin" {
  unset SERVICE_REPOSITORY GITHUB_REPOSITORY
  local root="${BATS_TEST_TMPDIR}/repository"
  mkdir -p "${root}/scripts"
  cp scripts/validate-chart.sh "${root}/scripts/"
  git -C "${root}" init --quiet
  git -C "${root}" remote add origin git@example.invalid:some-org/from-origin.git
  run "${root}/scripts/validate-chart.sh" "${chart}"
  assert_failure 1
  assert_output --partial "differs from the repository name 'from-origin'"
}

@test "validate-chart refuses a release record of another service" {
  sed -i.bak 's/^service: .*/service: another-service/' "${chart}/release.yaml"
  validate
  assert_failure 1
  assert_output --partial "release.yaml: service must be"
}

@test "validate-chart refuses a secret in a values file" {
  printf '    DATABASE_URL: postgres://localhost/app\n' >>"${chart}/values-test.yaml"
  validate
  assert_failure 1
  assert_output --partial "looks like a secret"
}

@test "validate-chart refuses a key that ends in a credential word" {
  local key
  for key in ACCESS_TOKEN SMTP_PASSWORD CLIENT_SECRET AWS_CREDENTIALS ENCRYPTION_KEY PRIVATE_KEY_PEM MAIL_API_KEY; do
    cp deploy/chart/values-test.yaml "${chart}/values-test.yaml"
    printf '    %s: value\n' "${key}" >>"${chart}/values-test.yaml"
    validate
    assert_failure 1
    assert_output --partial "looks like a secret"
  done
}

@test "validate-chart accepts a key that only mentions a credential" {
  printf '    ACCESS_TOKEN_TTL: 15m\n    PASSWORD_MIN_LENGTH: 12\n' >>"${chart}/values-test.yaml"
  PULLED_DIGEST="sha256:$(printf '0%.0s' {1..64})" validate
  assert_failure 1
  # The run passed the secret check and stopped later, at the digest.
  assert_output --partial "vilna-service.digest says"
}

@test "validate-chart refuses a URL with a password in a values file" {
  printf '    UPSTREAM: https://user:pass@example.invalid\n' >>"${chart}/values-prod.yaml"
  validate
  assert_failure 1
  assert_output --partial "looks like a secret"
}

@test "validate-chart refuses another digest of the library chart" {
  PULLED_DIGEST="sha256:$(printf '0%.0s' {1..64})" validate
  assert_failure 1
  assert_output --partial "vilna-service.digest says"
}

@test "validate-chart reads the digest of the chart, not the one of the Helm image" {
  PULLED_DIGEST="$(cat "${chart}/vilna-service.digest")" validate
  assert_success
  assert_output --partial "the chart is valid"
}

@test "validate-chart refuses a local library in CI" {
  CI=true VILNA_SERVICE_CHART_DIR="${BATS_TEST_TMPDIR}" validate
  assert_failure 2
  assert_output --partial "refused in CI"
}

@test "check-thin-chart accepts the chart" {
  run scripts/check-thin-chart.sh "${chart}"
  assert_success
}

@test "check-thin-chart refuses a template of its own" {
  echo 'kind: ConfigMap' >"${chart}/templates/own.yaml"
  run scripts/check-thin-chart.sh "${chart}"
  assert_failure 1
  assert_output --partial "templates/own.yaml: not one of"
}

@test "check-thin-chart refuses a body in an include file" {
  echo 'kind: ConfigMap' >>"${chart}/templates/all.yaml"
  run scripts/check-thin-chart.sh "${chart}"
  assert_failure 1
  assert_output --partial "must hold only the include"
}

@test "check-thin-chart refuses every kind that holds state or grants access" {
  local kind
  for kind in ClusterRole ClusterRoleBinding Role RoleBinding Secret PersistentVolumeClaim StatefulSet \
    Cluster Namespace CustomResourceDefinition Ingress; do
    printf 'apiVersion: v1\nkind: %s\n' "${kind}" >"${BATS_TEST_TMPDIR}/rendered.yaml"
    run scripts/check-thin-chart.sh "${chart}" "${BATS_TEST_TMPDIR}/rendered.yaml"
    assert_failure 1
    assert_output --partial "kind ${kind} is not allowed"
  done
}

@test "check-thin-chart refuses a forbidden kind behind quotes or in a flow mapping" {
  local line
  for line in '"kind": Secret' "'kind': 'Secret'" '{apiVersion: v1, kind: Secret}' '{"kind":"Secret"}'; do
    printf '%s\n' "${line}" >"${BATS_TEST_TMPDIR}/rendered.yaml"
    run scripts/check-thin-chart.sh "${chart}" "${BATS_TEST_TMPDIR}/rendered.yaml"
    assert_failure 1
    assert_output --partial "kind Secret is not allowed"
  done
}

@test "check-thin-chart refuses a port on the node" {
  printf 'kind: Service\nspec:\n  type: NodePort\n' >"${BATS_TEST_TMPDIR}/rendered.yaml"
  run scripts/check-thin-chart.sh "${chart}" "${BATS_TEST_TMPDIR}/rendered.yaml"
  assert_failure 1
  assert_output --partial "the entry is the edge"
}

@test "make validate-chart runs the chart validation" {
  run make --no-print-directory -n validate-chart
  assert_success
  assert_output --partial "scripts/validate-chart.sh"
}
