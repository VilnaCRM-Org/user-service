#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

# Supply-chain pinning gate (#452): scripts/workflow-lint/check-pinning.py fails on any unpinned
# `uses:`, image or default-branch clone. Each test builds a throw-away repository tree.

SHA="11d5960a326750d5838078e36cf38b85af677262"
DIGEST="sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

setup() {
  checker="$BATS_TEST_DIRNAME/../../../scripts/workflow-lint/check-pinning.py"
  tree="$BATS_TEST_TMPDIR/repo"
  mkdir -p "$tree/.github/workflows"
  write_pinned_tree
}

write_workflow() {
  printf 'name: t\non: push\njobs:\n  j:\n    runs-on: ubuntu-latest\n    steps:\n%s\n' "$1" > "$tree/.github/workflows/t.yml"
}

write_pinned_tree() {
  write_workflow "      - uses: actions/checkout@${SHA} # v4.4.0
      - uses: ./local-action
      - uses: docker://openapitools/openapi-diff@${DIGEST}
      - run: git clone --depth 1 --branch v1.0.0 https://example.com/x.git"
  printf 'services:\n  a:\n    image: ${A_IMAGE:-redis:8.0.0-alpine@%s}\n  b:\n    image: mongo:8.0.38@%s\n' "$DIGEST" "$DIGEST" > "$tree/docker-compose.yml"
  printf 'FROM php:8.4@%s AS base\nFROM base AS dev\nFROM scratch\n' "$DIGEST" > "$tree/Dockerfile"
  printf 'SCHEMATHESIS_IMAGE = schemathesis/schemathesis:4.9.5@%s\n' "$DIGEST" > "$tree/Makefile"
}

@test "the repository itself has no pinning finding" {
  run python3 "$checker" "$BATS_TEST_DIRNAME/../../.."
  assert_success
  assert_output --partial "0 finding(s)"
}

@test "an all-pinned tree passes" {
  run python3 "$checker" "$tree"
  assert_success
  assert_output --partial "0 finding(s)"
}

@test "a seeded actions/checkout@v4 fails" {
  write_workflow "      - uses: actions/checkout@v4"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "::error file=.github/workflows/t.yml,line=7::"
  assert_output --partial "full-length commit SHA"
}

@test "a SHA without a version comment fails" {
  write_workflow "      - uses: actions/checkout@${SHA}"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "needs a version comment"
}

@test "a SHA with a non-version comment fails" {
  write_workflow "      - uses: actions/checkout@${SHA} # trust me"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "needs a version comment"
}

@test "a third-party action pinned by tag fails" {
  write_workflow "      - uses: someowner/someaction@v1"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "full-length commit SHA"
}

@test "a docker:// action without a digest fails" {
  write_workflow "      - uses: docker://alpine:3.20"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "@sha256"
}

@test "a compose image without a digest fails" {
  printf 'services:\n  a:\n    image: redis:8.0.0-alpine\n' > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=docker-compose.yml,line=3"
}

@test "an unpinned default of a variable-driven compose image fails" {
  printf 'services:\n  a:\n    image: ${A_IMAGE:-mongo:${V:-8.0}}\n' > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "not pinned by digest"
}

@test "a :latest image fails even with a digest" {
  printf 'services:\n  a:\n    image: redis:latest@%s\n' "$DIGEST" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "not ':latest'"
}

@test "a :latest image without a digest fails" {
  printf 'services:\n  a:\n    image: redis:latest\n' > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "not pinned by digest"
}

@test "a Dockerfile FROM without a digest fails" {
  printf 'FROM php:8.4-alpine AS base\n' > "$tree/Dockerfile"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=Dockerfile,line=1"
}

@test "a stage-name FROM passes" {
  printf 'FROM php:8.4@%s AS frankenphp_base\nFROM frankenphp_base AS x\n' "$DIGEST" > "$tree/Dockerfile"
  run python3 "$checker" "$tree"
  assert_success
}

@test "an unpinned SCHEMATHESIS_IMAGE default fails in the Makefile and in a script" {
  printf 'SCHEMATHESIS_IMAGE = schemathesis/schemathesis:4.9.5\n' > "$tree/Makefile"
  run python3 "$checker" "$tree"
  assert_failure
  mkdir "$tree/scripts"
  printf 'SCHEMATHESIS_IMAGE=${SCHEMATHESIS_IMAGE:-schemathesis/schemathesis:4.9.5}\n' > "$tree/scripts/run.sh"
  printf 'SCHEMATHESIS_IMAGE = schemathesis/schemathesis:4.9.5@%s\n' "$DIGEST" > "$tree/Makefile"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=scripts/run.sh,line=1"
}

@test "a :latest image in a script fails" {
  mkdir "$tree/scripts"
  printf 'docker run --rm openapitools/openapi-diff:latest a b\n' > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "floating image reference"
}

@test "a git clone without --branch fails" {
  write_workflow "      - run: git clone --depth 1 https://example.com/x.git"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "git clone without --branch"
}

@test "a git clone with --branch on a continued line passes" {
  write_workflow '      - run: |
          git clone --depth 1 \
            --branch v1.0.0 https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_success
}

@test "actions under .github/actions are checked too" {
  mkdir -p "$tree/.github/actions/a"
  printf 'runs:\n  using: composite\n  steps:\n    - uses: actions/cache@v4\n' > "$tree/.github/actions/a/action.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/actions/a/action.yml,line=4"
}

@test "a Docker action image without a digest fails" {
  mkdir -p "$tree/.github/actions/a"
  printf 'runs:\n  using: docker\n  image: docker://alpine:3.8\n' > "$tree/.github/actions/a/action.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/actions/a/action.yml,line=3"
  assert_output --partial "@sha256"
}

@test "a digest-pinned Docker action image passes" {
  mkdir -p "$tree/.github/actions/a"
  printf 'runs:\n  using: docker\n  image: docker://alpine:3.8@%s\n' "$DIGEST" > "$tree/.github/actions/a/action.yml"
  run python3 "$checker" "$tree"
  assert_success
}

@test "a local Dockerfile Docker action image passes" {
  mkdir -p "$tree/.github/actions/a"
  printf 'runs:\n  using: docker\n  image: Dockerfile\n' > "$tree/.github/actions/a/action.yml"
  run python3 "$checker" "$tree"
  assert_success
}

@test "zizmor through lint-workflows.sh fails on a seeded unpinned third-party action" {
  write_workflow "      - uses: someowner/someaction@v1"
  sed -i 's/^    runs-on: ubuntu-latest/    runs-on: ubuntu-latest\n    timeout-minutes: 5/' "$tree/.github/workflows/t.yml"
  cd "$tree"
  run bash "$BATS_TEST_DIRNAME/../../../scripts/lint-workflows.sh" "$tree/.github/workflows"
  assert_failure
  assert_output --partial "unpinned-uses"
}

@test "a missing root fails closed" {
  run python3 "$checker" "$BATS_TEST_TMPDIR/does-not-exist"
  assert_failure
  assert_output --partial "::error::"
  refute_output --partial "0 finding(s)"
}

@test "a root without a workflow file fails closed" {
  rm -rf "$tree/.github"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "no .github/workflows"
}

@test "an unparsable workflow fails closed" {
  printf 'jobs: [unclosed\n' > "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "invalid YAML"
}

@test "an unpinned uses is reported with its annotation and text" {
  write_workflow "      - uses: actions/checkout@v4"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "::error file=.github/workflows/t.yml,line=7::'actions/checkout@v4' must be pinned to a full-length commit SHA"
}

@test "a quoted uses key is checked" {
  write_workflow "      - \"uses\": actions/checkout@v4"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "full-length commit SHA"
}

@test "a uses key with a space before the colon is checked" {
  write_workflow "      - uses : actions/checkout@v4"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "full-length commit SHA"
}

@test "a quoted uses value and a flow mapping are checked" {
  write_workflow "      - {uses: 'someowner/someaction@v1'}"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/workflows/t.yml,line=7"
}

@test "a quoted pinned uses value keeps its version comment" {
  write_workflow "      - uses: 'actions/checkout@${SHA}' # v4.4.0"
  run python3 "$checker" "$tree"
  assert_success
}

@test "a quoted image key in compose is checked" {
  printf "services:\n  a:\n    'image': redis:8.0.0\n  b:\n    {image: mongo:8.0}\n" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=docker-compose.yml,line=3"
  assert_output --partial "file=docker-compose.yml,line=5"
}

@test "an image reference with a non-default variable form fails closed" {
  printf 'services:\n  a:\n    image: ${IMG:?set it}@%s\n  b:\n    image: ${IMG}\n' "$DIGEST" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=docker-compose.yml,line=3"
  assert_output --partial "file=docker-compose.yml,line=5"
  assert_output --partial "is not resolvable"
}

@test "a git clone of a branch name fails" {
  write_workflow "      - run: git clone --depth 1 --branch main https://example.com/x.git"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "must be a literal version tag"
}

@test "a git clone with a variable branch fails" {
  write_workflow '      - run: git clone --depth 1 --branch "$tag" https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "must be a literal version tag"
}

@test "a git clone with --branch= and -b literal tags passes" {
  write_workflow '      - run: |
          git clone --branch=v1.0.0 https://example.com/x.git
          git -C dir clone -b 2.2.4 https://example.com/y.git'
  run python3 "$checker" "$tree"
  assert_success
}

@test "a --branch in a comment does not satisfy a git clone" {
  write_workflow '      - run: |
          git clone https://example.com/x.git # --branch v1.0.0'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "git clone without --branch"
}

@test "a --branch of another command on the same line does not satisfy a git clone" {
  write_workflow '      - run: git clone https://example.com/x.git && git checkout --branch v1.0.0'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "git clone without --branch"
}

@test "a commented-out git clone with a literal tag passes and one without fails" {
  write_workflow '      - run: |
          # git clone --branch v1.0.0 https://example.com/x.git
          echo ok'
  run python3 "$checker" "$tree"
  assert_success
  write_workflow '      - run: |
          # see git clone docs
          echo ok'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "line=8::git clone without --branch"
}

@test "a git clone is numbered by the first line of its continuation" {
  write_workflow '      - run: |
          echo one
          git clone --depth 1 \
            https://example.com/x.git
          echo two
          git clone https://example.com/y.git'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/workflows/t.yml,line=9::"
  assert_output --partial "file=.github/workflows/t.yml,line=12::"
}

@test "a git clone under .github/actions is checked" {
  mkdir -p "$tree/.github/actions/a"
  printf 'runs:\n  using: composite\n  steps:\n    - run: git clone https://example.com/x.git\n      shell: bash\n' > "$tree/.github/actions/a/action.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/actions/a/action.yml,line=4"
}

@test "a plain image assignment in a script is checked" {
  mkdir "$tree/scripts"
  printf 'FOO_IMAGE="php:8.4-cli"\nexport BAR_IMAGE=alpine:3.20\nreadonly BAZ_IMAGE=redis:8\n' > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=scripts/run.sh,line=1"
  assert_output --partial "file=scripts/run.sh,line=2"
  assert_output --partial "file=scripts/run.sh,line=3"
}

@test "every image of one script line is checked" {
  mkdir "$tree/scripts"
  printf 'echo ${A_IMAGE:-php:8.4@%s} ${B_IMAGE:-alpine:3.20}\n' "$DIGEST" > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "alpine:3.20"
}

@test "a pinned image assignment in a script passes" {
  mkdir "$tree/scripts"
  printf 'readonly X_IMAGE=php:8.4@%s\n' "$DIGEST" > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_success
}

@test "latest-alpine is not mistaken for :latest" {
  mkdir "$tree/scripts"
  printf 'echo see redis:latest-alpine\n' > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_success
}

@test "a missing PyYAML fails closed with an install hint" {
  mkdir "$BATS_TEST_TMPDIR/noyaml"
  printf 'raise ImportError("hidden for the test")\n' > "$BATS_TEST_TMPDIR/noyaml/yaml.py"
  PYTHONPATH="$BATS_TEST_TMPDIR/noyaml" run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "needs PyYAML"
  assert_output --partial "python3-yaml"
  assert_output --partial "PEP 668"
  refute_output --partial "0 finding(s)"
}

@test "an unparsable workflow is reported at the line where parsing stopped" {
  printf 'name: t\non: push\njobs:\n  j:\n    steps: [unclosed\n    runs-on: x\n' > "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/workflows/t.yml,line=6::invalid YAML"
}

@test "a uses key outside an invocation is not checked" {
  write_workflow "      - run: echo ok
        env:
          uses: stable
      - uses: actions/checkout@${SHA} # v4.4.0
        with:
          uses: x"
  run python3 "$checker" "$tree"
  assert_success
}

@test "a reusable workflow job uses is checked" {
  printf 'name: t\non: push\njobs:\n  j:\n    uses: owner/repo/.github/workflows/w.yml@main\n' > "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/workflows/t.yml,line=5::"
}

@test "a composite action step uses is checked and a with key of it is not" {
  mkdir -p "$tree/.github/actions/a"
  printf 'runs:\n  using: composite\n  steps:\n    - uses: actions/cache@%s # v4.0.0\n      with:\n        uses: stable\n    - uses: actions/cache@v4\n' "$SHA" > "$tree/.github/actions/a/action.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/actions/a/action.yml,line=7::"
  refute_output --partial "line=6"
}

@test "an image key under compose labels is not an image" {
  printf 'services:\n  a:\n    image: redis:8.0.0@%s\n    labels:\n      image: release-banner\nx-meta:\n  image: banner\n' "$DIGEST" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_success
}

@test "an unpinned scalar job container fails" {
  write_workflow "      - run: echo ok"
  sed -i 's/^    runs-on: ubuntu-latest/    runs-on: ubuntu-latest\n    container: node:20/' "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/workflows/t.yml,line=6::image 'node:20' is not pinned by digest"
}

@test "an unpinned mapping job container fails" {
  write_workflow "      - run: echo ok"
  sed -i 's/^    runs-on: ubuntu-latest/    runs-on: ubuntu-latest\n    container:\n      image: node:20/' "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/workflows/t.yml,line=7::"
}

@test "an unpinned service image fails in scalar and mapping form" {
  write_workflow "      - run: echo ok"
  sed -i 's/^    runs-on: ubuntu-latest/    runs-on: ubuntu-latest\n    services:\n      db:\n        image: postgres:16\n      cache: redis:8/' "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/workflows/t.yml,line=8::image 'postgres:16'"
  assert_output --partial "file=.github/workflows/t.yml,line=9::image 'redis:8'"
}

@test "an expression job container image fails closed" {
  write_workflow "      - run: echo ok"
  sed -i 's/^    runs-on: ubuntu-latest/    runs-on: ubuntu-latest\n    container:\n      image: ${{ matrix.image }}/' "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "is not resolvable"
}

@test "digest-pinned job container and service images pass" {
  write_workflow "      - run: echo ok"
  sed -i "s/^    runs-on: ubuntu-latest/    runs-on: ubuntu-latest\n    container: node:20@${DIGEST}\n    services:\n      db:\n        image: postgres:16@${DIGEST}/" "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_success
}

@test "a version comment after a flow mapping is accepted" {
  write_workflow "      - {uses: actions/checkout@${SHA}} # v4.4.0
      - {name: x, uses: actions/checkout@${SHA}} # v4.4.0"
  run python3 "$checker" "$tree"
  assert_success
}

@test "a flow mapping without a version comment fails" {
  write_workflow "      - {uses: actions/checkout@${SHA}}"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "needs a version comment"
}

@test "a comment line ending in a backslash does not swallow the next git clone" {
  write_workflow '      - run: |
          # note \
          git clone https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/workflows/t.yml,line=9::"
}

@test "a git clone inside a here-document body is checked" {
  write_workflow "      - run: |
          cat <<EOF > a.txt
          git clone https://example.com/x.git
          EOF
          bash <<'EOF'
          git clone https://example.com/y.git
          EOF
          cat <<EOF
          git clone --branch v1.0.0 https://example.com/z.git
          EOF"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "line=9::git clone without --branch"
  assert_output --partial "line=12::git clone without --branch"
  refute_output --partial "line=15::"
}

@test "a git clone inside a command substitution is checked" {
  write_workflow '      - run: |
          out="$(git clone https://example.com/x.git 2>&1)"
          out2=$(git clone --branch v1.0.0 https://example.com/y.git)
          out3=`git clone https://example.com/z.git`'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "line=8::git clone without --branch"
  refute_output --partial "line=9::"
  assert_output --partial "line=10::git clone without --branch"
}

@test "an echoed here-document marker does not hide a git clone" {
  write_workflow "      - run: |
          for i in 1 2; do
            echo '<<done'
            git clone https://example.com/x.git
          done"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "line=10::git clone without --branch"
}

@test "an option argument is not taken for the branch" {
  write_workflow '      - run: git clone --template --branch=v1.0.0 https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "git clone without --branch"
  write_workflow '      - run: git clone --depth 1 --branch v1.0.0 https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_success
  write_workflow '      - run: git clone --templ x -bv1.0.0 https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_success
}

@test "a git clone that cannot be parsed fails" {
  write_workflow "      - run: git clone --branch 'v1.0.0 https://example.com/x.git"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "cannot be parsed"
}

@test "an unterminated here-document opener does not hide later clones" {
  write_workflow '      - run: |
          echo $((1<<2))
          git clone https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=.github/workflows/t.yml,line=9::"
}

@test "a git clone inside bash -c and sh -c bodies is checked" {
  write_workflow "      - run: |
          bash -c 'git clone --branch v1.0.0 https://example.com/x.git'
          sh -ec \"git clone https://example.com/y.git\"
          bash -o pipefail -c 'git clone --branch main https://example.com/z.git'"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "line=9::git clone without --branch"
  assert_output --partial "line=10::git clone --branch 'main'"
  refute_output --partial "line=8::"
}

@test "options end at -- for a git clone branch" {
  write_workflow '      - run: git clone -- https://example.com/x.git --branch=v1.0.0'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "git clone without --branch"
}

@test "a git clone with --branch before -- passes" {
  write_workflow '      - run: git clone --branch v1.0.0 -- https://example.com/x.git dir'
  run python3 "$checker" "$tree"
  assert_success
}

@test "the last repeated --branch decides" {
  write_workflow '      - run: git clone --branch v1.0.0 --branch main https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "--branch 'main'"
  write_workflow '      - run: git clone --branch main -b v1.0.0 https://example.com/x.git'
  run python3 "$checker" "$tree"
  assert_success
}

@test "an environment-overridable image default in a script fails even when pinned" {
  mkdir "$tree/scripts"
  printf 'X_IMAGE=${X_IMAGE:-php:8.4@%s}\n' "$DIGEST" > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "can override this image pin"
}

@test "a trailing shell comment is not an image assignment" {
  mkdir "$tree/scripts"
  printf 'echo ready # OLD_IMAGE=alpine:3.20\n# OLD_IMAGE=alpine:3.20\necho ready # OLD_IMAGE=alpine:latest\necho ready;# OLD_IMAGE=alpine:3.20\n' > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_success
  printf 'echo "#" X_IMAGE=alpine:3.20 # c\necho "# X_IMAGE=a:1"\n' > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=scripts/run.sh,line=1"
}

@test "an unquoted image assignment ends at a shell token boundary" {
  mkdir "$tree/scripts"
  printf 'readonly X_IMAGE=redis:8@%s; docker run "$X_IMAGE"\n' "$DIGEST" > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_success
  printf 'X_IMAGE=redis:8; docker run "$X_IMAGE"\n' > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "redis:8"
}

@test "an assign-default image expansion in a script fails" {
  mkdir "$tree/scripts"
  for form in ':=' '=' '-'; do
    printf 'echo ${X_IMAGE%sphp:8.4@%s}\n' "$form" "$DIGEST" > "$tree/scripts/run.sh"
    run python3 "$checker" "$tree"
    assert_failure
    assert_output --partial "can override this image pin"
  done
  printf 'echo ${X_IMAGE:=php:8.4}\n' > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "not pinned by digest"
}

@test "a compose service reports only its effective image" {
  printf 'x-base: &base\n  image: alpine:3.20\nservices:\n  a:\n    <<: *base\n    image: alpine:3.20@%s\n' "$DIGEST" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_success
  printf 'x-base: &base\n  image: alpine:3.20\nservices:\n  a:\n    <<: *base\n' > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "alpine:3.20"
}

@test "within a compose merge sequence the earlier source wins" {
  printf 'x-a: &a\n  image: alpine:3.20@%s\nx-b: &b\n  image: alpine:3.19\nservices:\n  s:\n    <<: [*a, *b]\n' "$DIGEST" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_success
}

@test "a compose service replaced by an explicit one of the same name reports only the explicit image" {
  printf 'x-svc: &svc\n  a:\n    image: alpine:3.20\nservices:\n  <<: *svc\n  a:\n    image: alpine:3.20@%s\n' "$DIGEST" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_success
  printf 'x-svc: &svc\n  a:\n    image: alpine:3.20\nservices:\n  <<: *svc\n  b:\n    image: alpine:3.20@%s\n' "$DIGEST" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "alpine:3.20"
}

@test "a command separator inside a quoted substitution ends the git clone" {
  write_workflow '      - run: |
          out="$(git clone https://example.com/x.git; echo --branch v1.0.0 )"
          bash -c "git clone https://example.com/y.git && echo --branch v1.0.0"'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "line=8::git clone without --branch"
  assert_output --partial "line=9::git clone without --branch"
}

@test "nested quotes inside a quoted substitution do not hide a later --branch" {
  write_workflow '      - run: |
          out="$(git clone --branch v1.0.0 --depth "1" --branch main https://example.com/x.git)"
          ok="$(git clone --branch v1.0.0 --depth "1" https://example.com/y.git)"
          bash -c "git clone --branch v1.0.0 https://example.com/z.git"
          bash -c '"'"'git clone --branch v1.0.0 https://example.com/w.git'"'"' && true'
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "line=8::git clone --branch 'main' must be a literal version tag"
  refute_output --partial "line=9::"
  refute_output --partial "line=10::"
  refute_output --partial "line=11::"
}

@test "a duplicate image key in a workflow service fails at the second key" {
  printf 'name: t\non: push\njobs:\n  j:\n    runs-on: ubuntu-latest\n    services:\n      db:\n        image: redis:8@%s\n        image: redis:latest\n    steps:\n      - run: echo\n' "$DIGEST" > "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "::error file=.github/workflows/t.yml,line=9::duplicate key 'image' in one mapping"
}

@test "a duplicate image key in a compose file fails at the second key" {
  printf 'services:\n  a:\n    image: redis:8@%s\n    image: redis:latest\n' "$DIGEST" > "$tree/docker-compose.yml"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "::error file=docker-compose.yml,line=4::duplicate key 'image' in one mapping"
}

@test "an explicit pinned service image overrides an unpinned merged base" {
  printf 'name: t\non: push\nx-base: &base\n  image: redis:8\njobs:\n  j:\n    runs-on: ubuntu-latest\n    services:\n      db:\n        <<: *base\n        image: redis:8@%s\n    steps:\n      - run: echo\n' "$DIGEST" > "$tree/.github/workflows/t.yml"
  run python3 "$checker" "$tree"
  assert_success
  assert_output --partial "0 finding(s)"
}

@test "a hash after a closing parenthesis does not start a comment" {
  mkdir "$tree/scripts"
  printf 'docker run $(printf x)#text alpine:latest\n' > "$tree/scripts/run.sh"
  run python3 "$checker" "$tree"
  assert_failure
  assert_output --partial "file=scripts/run.sh,line=1"
  assert_output --partial "alpine:latest"
}
