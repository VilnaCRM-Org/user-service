#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

# Super-Linter must be a blocking, read-only check (#447); the autofix patch is opt-in through the
# `lint-autofix` label and never blocks the pull request. Nothing commits the patch (#450).

LINT=".github/workflows/code-lint-and-prettify.yml"
AUTOFIX=".github/workflows/lint-autofix.yml"

@test "the blocking lint workflow keeps the lint job" {
  run grep -E '^  lint:$' "$LINT"
  assert_success
}

@test "the blocking lint workflow does not continue on error" {
  run grep -n 'continue-on-error' "$LINT"
  assert_failure
}

@test "the blocking lint workflow has no FIX_ option" {
  run grep -n 'FIX_' "$LINT"
  assert_failure
}

@test "the blocking lint workflow lints changed files only" {
  run grep -E '^\s+VALIDATE_ALL_CODEBASE: false$' "$LINT"
  assert_success
}

@test "the blocking lint workflow checks out the default merge commit" {
  run grep -A4 -E 'uses: actions/checkout@' "$LINT"
  assert_success
  refute_output --partial 'ref:'
  run grep -n 'ref:' "$LINT"
  assert_failure
}

@test "the blocking lint workflow uploads no artifacts" {
  run grep -n 'upload-artifact' "$LINT"
  assert_failure
}

@test "the autofix workflow is gated on the lint-autofix label" {
  run grep -F "if: contains(github.event.pull_request.labels.*.name, 'lint-autofix')" "$AUTOFIX"
  assert_success
}

@test "the autofix workflow never blocks the pull request" {
  run grep -E '^\s+continue-on-error: true$' "$AUTOFIX"
  assert_success
}

@test "the autofix workflow uses no secrets" {
  run grep -nE 'secrets[[:space:]]*(\.|\[)' "$AUTOFIX"
  assert_failure
}

@test "the autofix workflow is read-only" {
  run grep -nE '(:[[:space:]]*write([[:space:]]|$)|write-all)' "$AUTOFIX"
  assert_failure
}

# Lists the workflows that react to a pull request and can write to a repository branch.
commit_capable_pull_request_workflows() {
  python3 - "$1" <<'PY'
import glob, json, os, re, subprocess, sys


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


def trigger_names(document):
    # `on` may be a scalar, a list or a mapping; PyYAML reads the bare key `on` as True.
    value = (document or {}).get("on", (document or {}).get(True))
    if isinstance(value, str):
        return [value]
    if isinstance(value, list):
        return [str(name) for name in value]
    return [str(name) for name in (value or {})]


patterns = [
    r"\bgit\s+(?:-\S+\s+\S+\s+)*commit\b", r"\bgit\s+push\b", r"\bgit\s+am\b",
    r"\bgit\s+apply\b[^\n]*--index", r"\bgit\s+apply\b[^\n]*--cached",
    r"stefanzweifel/git-auto-commit-action", r"EndBug/add-and-commit",
    r"peter-evans/create-pull-request", r"ad-m/github-push-action",
]
for path in sorted(glob.glob(os.path.join(sys.argv[1], "*.y*ml"))):
    if not any(name.startswith("pull_request") for name in trigger_names(load_yaml(path))):
        continue
    text = open(path, encoding="utf-8").read()
    code = "\n".join(l for l in text.splitlines() if not l.lstrip().startswith("#"))
    for pattern in patterns:
        if re.search(pattern, code, re.I):
            print(f"{os.path.basename(path)}: {pattern}")
PY
}

@test "no pull_request workflow can commit, push or open a pull request" {
  run commit_capable_pull_request_workflows .github/workflows
  assert_success
  assert_output ""
}

@test "the scan catches a pull_request workflow that commits and ignores scheduled ones" {
  mkdir -p "$BATS_TEST_TMPDIR/wf"
  printf 'name: x\non:\n  pull_request:\njobs:\n  a:\n    steps:\n      - run: git push origin HEAD\n      - uses: EndBug/add-and-commit@abc\n' > "$BATS_TEST_TMPDIR/wf/bad.yml"
  printf 'name: s\non: pull_request\njobs:\n  a:\n    steps:\n      - run: git push origin HEAD\n' > "$BATS_TEST_TMPDIR/wf/scalar.yml"
  printf 'name: l\non: [push, pull_request]\njobs:\n  a:\n    steps:\n      - run: git push origin HEAD\n' > "$BATS_TEST_TMPDIR/wf/list.yml"
  printf 'name: y\non:\n  schedule:\n    - cron: "0 0 * * *"\njobs:\n  a:\n    steps:\n      - run: git push origin HEAD\n' > "$BATS_TEST_TMPDIR/wf/ok.yml"
  run commit_capable_pull_request_workflows "$BATS_TEST_TMPDIR/wf"
  assert_output --partial "bad.yml"
  assert_output --partial "scalar.yml"
  assert_output --partial "list.yml"
  refute_output --partial "ok.yml"
}

@test "autorelease and template-sync are not pull_request workflows" {
  run grep -E '^\s+pull_request' .github/workflows/autorelease.yml .github/workflows/template-sync.yml
  assert_failure
}

@test "the autofix workflow documents that the developer applies the patch with git apply" {
  run grep -F 'git apply' "$AUTOFIX"
  assert_success
}

@test "the autofix workflow uploads the patch as the lint-fixes-patch artifact" {
  run grep -F 'name: lint-fixes-patch' "$AUTOFIX"
  assert_success
}

filter_regex() {
  # YAML single quotes keep backslashes literal, so the raw value is the regex.
  grep -E '^\s+FILTER_REGEX_EXCLUDE:' "$1" | head -n1 | sed -E "s/^[^:]+:[[:space:]]*'(.*)'[[:space:]]*\$/\1/"
}

@test "both workflows use the same exclude pattern" {
  [ "$(filter_regex "$LINT")" = "$(filter_regex "$AUTOFIX")" ]
}

@test "the exclude pattern matches generated specs and load tests" {
  regex="$(filter_regex "$LINT")"
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ ".github/openapi-spec/spec.yaml" "$regex"
  assert_success
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ ".github/graphql-spec/spec" "$regex"
  assert_success
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "tests/Load/x.js" "$regex"
  assert_success
}

@test "the exclude pattern matches the absolute paths super-linter filters" {
  regex="$(filter_regex "$LINT")"
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/.github/openapi-spec/spec.yaml" "$regex"
  assert_success
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/.github/graphql-spec/spec" "$regex"
  assert_success
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/tests/Load/x.js" "$regex"
  assert_success
}

@test "the exclude pattern does not match regular sources" {
  regex="$(filter_regex "$LINT")"
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "src/a.yml" "$regex"
  assert_failure
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/src/a.yml" "$regex"
  assert_failure
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/docs/tests/Loader.md" "$regex"
  assert_failure
}

@test "the exclude pattern matches only repository-root paths" {
  regex="$(filter_regex "$LINT")"
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "docs/tests/Load/example.yaml" "$regex"
  assert_failure
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "/github/workspace/docs/tests/Load/example.yaml" "$regex"
  assert_failure
  run bash -c 'printf "%s\n" "$1" | grep -E "$2"' _ "docs/.github/openapi-spec/spec.yaml" "$regex"
  assert_failure
}
