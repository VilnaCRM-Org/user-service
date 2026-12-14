# Shared fixture for the validate-configuration suites: a throw-away git repository that holds the
# smallest set of files the script reads, on a `main` branch with a `feature` branch checked out.

setup_lockdown_repo() {
  TEMP_REPO="$(mktemp -d)"
  mkdir -p "$TEMP_REPO/scripts" "$TEMP_REPO/.github/workflows" "$TEMP_REPO/config/packages"
  cp scripts/validate-configuration.sh scripts/config_invariants*.py "$TEMP_REPO/scripts/"

  for dir in src/Shared/Application src/Shared/Domain src/Shared/Infrastructure \
    config/doctrine tests/Unit tests/Integration tests/Behat; do
    mkdir -p "$TEMP_REPO/$dir"
    touch "$TEMP_REPO/$dir/.gitkeep"
  done

  cat > "$TEMP_REPO/infection.json5" <<'EOF'
{
  "source": {
    "directories": [
      "src"
    ],
  },
  "minMsi": 100,
  "minCoveredMsi": 100,
}
EOF
  for file in phpinsights.php phpinsights-tests.php; do
    complexity=94
    [ "$file" = "phpinsights-tests.php" ] && complexity=95
    printf '%s\n' "<?php" "return ['requirements' => [" "    'min-quality' => 100," \
      "    'min-complexity' => $complexity," "    'min-architecture' => 100," "    'min-style' => 100," "]];" \
      > "$TEMP_REPO/$file"
  done
  printf '%s\n' "APP_ENV=dev" "CORS_ALLOW_ORIGIN='(?!)'" > "$TEMP_REPO/.env"
  cat > "$TEMP_REPO/config/packages/nelmio_cors.yaml" <<'EOF'
nelmio_cors:
  defaults:
    origin_regex: true
    allow_methods: ['GET', 'POST']
when@dev:
  nelmio_cors:
    defaults:
      allow_origin: ['%env(CORS_ALLOW_ORIGIN)%']
when@test:
  nelmio_cors:
    defaults:
      allow_origin: ['%env(CORS_ALLOW_ORIGIN)%']
when@prod:
  nelmio_cors:
    defaults:
      allow_origin: ['%env(CORS_ALLOW_ORIGIN)%']
EOF
  cat > "$TEMP_REPO/Dockerfile" <<'EOF'
FROM scratch AS frankenphp_base
ENV APP_ENV=prod

FROM frankenphp_base AS frankenphp_dev
ENV APP_ENV=dev \
    XDEBUG_MODE=off

FROM frankenphp_base AS frankenphp_prod
ENV FRANKENPHP_CONFIG="import worker.Caddyfile"

FROM frankenphp_base AS app_workers
RUN true
EOF
  cat > "$TEMP_REPO/docker-compose.yml" <<'EOF'
services:
  php:
    build:
      context: .
      target: frankenphp_prod
    environment:
      SERVER_NAME: ${SERVER_NAME:-localhost}
  app-prod:
    build:
      context: .
      target: frankenphp_prod
    environment:
      APP_ENV: prod
  workers:
    build:
      context: .
      target: app_workers
    environment:
      - container=docker
EOF
  printf '%s\n' "services:" "  php:" "    environment:" "      APP_SECRET: x" > "$TEMP_REPO/docker-compose.prod.yml"
  printf '%s\n' "infection:" "	php vendor/bin/infection --configuration=infection.json5" > "$TEMP_REPO/Makefile"
  echo "base" > "$TEMP_REPO/psalm.xml"

  git -C "$TEMP_REPO" init -q -b main
  git -C "$TEMP_REPO" config user.email "bats@example.com"
  git -C "$TEMP_REPO" config user.name "Bats"
  git -C "$TEMP_REPO" config commit.gpgsign false
  git -C "$TEMP_REPO" add -A
  git -C "$TEMP_REPO" commit -q -m "base"
  git -C "$TEMP_REPO" checkout -q -b feature
}

commit_all() {
  git -C "$TEMP_REPO" add -A
  git -C "$TEMP_REPO" commit -q -m "change"
}

# Runs the script like the Config lockdown workflow does, from inside the fixture repository.
run_lockdown() {
  run env -u CONFIG_CHANGE_APPROVED CI=true BASE_REF=main "$@" "$TEMP_REPO/scripts/validate-configuration.sh"
}
