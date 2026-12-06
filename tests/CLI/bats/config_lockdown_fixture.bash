# Shared fixture for the validate-configuration suites: a throw-away git repository that holds the
# smallest set of files the script reads, on a `main` branch with a `feature` branch checked out.

setup_lockdown_repo() {
  TEMP_REPO="$(mktemp -d)"
  mkdir -p "$TEMP_REPO/scripts" "$TEMP_REPO/.github/workflows" "$TEMP_REPO/config/packages"
  cp scripts/validate-configuration.sh "$TEMP_REPO/scripts/"

  for dir in src/Shared/Application src/Shared/Domain src/Shared/Infrastructure \
    config/doctrine tests/Unit tests/Integration tests/Behat; do
    mkdir -p "$TEMP_REPO/$dir"
    touch "$TEMP_REPO/$dir/.gitkeep"
  done

  printf '%s\n' '{' '  "minMsi": 100,' '  "minCoveredMsi": 100,' '}' > "$TEMP_REPO/infection.json5"
  for file in phpinsights.php phpinsights-tests.php; do
    complexity=94
    [ "$file" = "phpinsights-tests.php" ] && complexity=95
    printf '%s\n' "<?php" "return ['requirements' => [" "    'min-quality' => 100," \
      "    'min-complexity' => $complexity," "    'min-architecture' => 100," "    'min-style' => 100," "]];" \
      > "$TEMP_REPO/$file"
  done
  printf '%s\n' "APP_ENV=dev" "CORS_ALLOW_ORIGIN='(?!)'" > "$TEMP_REPO/.env"
  printf '%s\n' "nelmio_cors:" "  paths:" "    '^/api/':" "      allow_origin: ['%env(CORS_ALLOW_ORIGIN)%']" \
    > "$TEMP_REPO/config/packages/nelmio_cors.yaml"
  printf '%s\n' "FROM scratch" "ENV APP_ENV=prod" > "$TEMP_REPO/Dockerfile"
  printf '%s\n' "services:" "  php:" "    environment:" "      APP_ENV: prod" > "$TEMP_REPO/docker-compose.yml"
  printf '%s\n' "services:" "  php:" "    environment:" "      APP_SECRET: x" > "$TEMP_REPO/docker-compose.prod.yml"
  printf '%s\n' "infection:" "	php vendor/bin/infection --configuration=infection.json5" > "$TEMP_REPO/Makefile"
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

# Runs the script like the Config lockdown workflow does, from inside the fixture repository.
run_lockdown() {
  run env -u CONFIG_CHANGE_APPROVED CI=true BASE_REF=main "$@" "$TEMP_REPO/scripts/validate-configuration.sh"
}
