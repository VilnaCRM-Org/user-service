#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

# Regression tests for issue #443: the Makefile must not mark every goal as
# phony, otherwise a typo or a removed target silently succeeds.

# Extracts every make target invoked from the workflow files and composite
# actions below $1 (default: .github). Prints one "<file>: <target>" per line.
extract_workflow_make_targets() {
  python3 -I - "${1:-.github}" <<'PY'
import json
import os
import re
import subprocess
import sys

root = sys.argv[1]
value_flags = {'-C', '-f', '-I', '-o', '-W', '-E', '--directory', '--file', '--makefile',
               '--include-dir', '--old-file', '--what-if', '--eval'}
segment_split = re.compile(r'&&|\|\||[;|&()`]')


def targets_from(tokens):
    found = []
    skip_next = False
    for index, token in enumerate(tokens):
        if skip_next:
            skip_next = False
            continue
        if token in value_flags:
            skip_next = True
            continue
        if token == '-j' and index + 1 < len(tokens) and tokens[index + 1].isdigit():
            skip_next = True
            continue
        if token.startswith('-') or '=' in token or '$' in token:
            continue
        if re.match(r'^[A-Za-z0-9_./-]+$', token):
            found.append(token)
    return found


def literal_or_blank(match):
    # Keep a quoted literal word such as "behat", so a typo in it is still
    # checked; drop dynamic or multi-word strings such as "$TARGET" or "a b".
    inner = match.group(1) if match.group(1) is not None else match.group(2)
    return inner if re.fullmatch(r'[A-Za-z0-9_./-]+', inner) else ''


def load_yaml(path):
    # Decode the workflow with a real YAML parser, so a quoted or folded run
    # value is checked as the shell sees it. PyYAML is tried first; the
    # Symfony YAML component installed by Composer is the fallback.
    try:
        import yaml
    except ImportError:
        yaml = None
    if yaml is not None:
        with open(path, encoding='utf-8') as handle:
            return yaml.safe_load(handle)
    php = ('require "vendor/autoload.php"; echo json_encode('
           'Symfony\\Component\\Yaml\\Yaml::parseFile($argv[1]));')
    try:
        decoded = subprocess.run(['php', '-r', php, path], check=True,
                                 capture_output=True, text=True).stdout
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(f'Cannot parse {path}: install PyYAML or run composer install ({error})')
    return json.loads(decoded)


def run_scripts(node):
    if isinstance(node, dict):
        for key, value in node.items():
            if key == 'run' and isinstance(value, str):
                yield value
            else:
                yield from run_scripts(value)
    elif isinstance(node, list):
        for item in node:
            yield from run_scripts(item)


for directory, _, files in os.walk(root):
    for name in sorted(files):
        if not name.endswith(('.yml', '.yaml')):
            continue
        path = os.path.join(directory, name)
        for script in run_scripts(load_yaml(path)):
            for line in script.splitlines():
                if line.strip().startswith('#'):
                    continue
                line = re.sub(r'\$\{\{.*?\}\}', '', line)
                line = re.sub(r'\$[({]MAKE[)}]', 'make', line)
                line = re.sub(r'"([^"]*)"|\'([^\']*)\'', literal_or_blank, line)
                line = re.sub(r'\s#.*$', '', line)
                for segment in segment_split.split(line):
                    tokens = segment.split()
                    if 'make' not in tokens:
                        continue
                    for target in targets_from(tokens[tokens.index('make') + 1:]):
                        print(f'{path}: {target}')
PY
}

# Prints the real targets declared by the Makefile, one per line.
makefile_targets() {
  make -pqn 2>/dev/null </dev/null \
    | awk '/^# Not a target:/ {skip=1; next} skip {skip=0; next} /^[A-Za-z0-9_.\/-]+:/ {sub(/:.*/, ""); print}' \
    | grep -v '^\.' \
    | sort -u
}

@test "make fails with a non-zero exit code for an unknown target" {
  run make definitely-not-a-target
  assert_failure
  assert_output --partial "No rule to make target 'definitely-not-a-target'"
}

@test "make fails when an unknown target follows a real target" {
  run make -n help definitely-not-a-target
  assert_failure
  assert_output --partial "No rule to make target 'definitely-not-a-target'"
}

@test "make does not declare every requested goal as phony" {
  run grep -nE '^\.PHONY:.*MAKECMDGOALS' Makefile
  assert_failure
}

@test "target extraction handles make -C, variables, \$(MAKE) and multiple targets" {
  fixture="$BATS_TEST_TMPDIR/.github/workflows"
  mkdir -p "$fixture"
  cat > "$fixture/sample.yml" <<'YML'
jobs:
  sample:
    steps:
      - name: make ignored-in-name
        run: |
          make -C sub -j 4 alpha VAR=x
          $(MAKE) beta && make gamma delta --no-print-directory
          make epsilon # make commented
          echo done | make zeta; make "$DYNAMIC" ${{ matrix.target }}
          make -n eta VAR="a b"
          make "theta" 'iota' "echo make kappa"
      - run: "make lambda VAR=1"
      - run: >-
          make mu
YML
  run extract_workflow_make_targets "$BATS_TEST_TMPDIR/.github"
  assert_success
  assert_output "$fixture/sample.yml: alpha
$fixture/sample.yml: beta
$fixture/sample.yml: gamma
$fixture/sample.yml: delta
$fixture/sample.yml: epsilon
$fixture/sample.yml: zeta
$fixture/sample.yml: eta
$fixture/sample.yml: theta
$fixture/sample.yml: iota
$fixture/sample.yml: lambda
$fixture/sample.yml: mu"
}

@test "every make target invoked by a workflow exists in the Makefile" {
  run extract_workflow_make_targets "${MAKE_TARGET_SCAN_DIR:-.github}"
  assert_success
  [ -n "$output" ]
  invoked="$output"

  known="$(makefile_targets)"
  [ -n "$known" ]

  missing=""
  while IFS= read -r entry; do
    target="${entry##*: }"
    if ! grep -qxF -- "$target" <<<"$known"; then
      missing+="${entry}"$'\n'
    fi
  done <<<"$invoked"

  if [ -n "$missing" ]; then
    echo "Workflows call make targets that the Makefile does not define:" >&2
    echo "$missing" >&2
    return 1
  fi
}
