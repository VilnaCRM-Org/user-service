#!/usr/bin/env bats

load 'bats-support/load'
load 'bats-assert/load'

setup() {
  work="$BATS_TEST_TMPDIR/lint-patch"
  repo="$work/repo"
  patch_file="$work/lint-fixes.patch"
  mkdir -p "$repo/docs" "$repo/.github/workflows"
  git -C "$repo" init -q
  git -C "$repo" config user.email "bats@example.com"
  git -C "$repo" config user.name "Bats"
  git -C "$repo" config core.fileMode true
  printf 'one\n' > "$repo/README.md"
  printf 'one\n' > "$repo/docs/a.md"
  printf 'one\n' > "$repo/.github/workflows/ci.yml"
  ln -s README.md "$repo/link.md"
  git -C "$repo" add -A
  git -C "$repo" commit -q -m "init"
}

teardown() {
  rm -rf "$work"
}

make_patch() {
  git -C "$repo" diff --binary "$@" > "$patch_file"
  git -C "$repo" reset -q --hard
  git -C "$repo" clean -fdq
}

validate() {
  run bash scripts/validate-lint-patch.sh "$patch_file" "$repo"
}

@test "validate-lint-patch reports an empty patch" {
  : > "$patch_file"
  validate
  assert_success
  assert_output "empty"
}

@test "validate-lint-patch accepts a modification of an existing file" {
  printf 'two\n' >> "$repo/README.md"
  make_patch
  validate
  assert_success
  assert_output "ok"
}

@test "validate-lint-patch rejects a change under .github/workflows" {
  printf 'two\n' >> "$repo/.github/workflows/ci.yml"
  make_patch
  validate
  assert_failure
  assert_output --partial "::error::The patch touches the workflow file .github/workflows/ci.yml"
}

@test "validate-lint-patch rejects a mode change" {
  chmod +x "$repo/README.md"
  make_patch
  validate
  assert_failure
  assert_output --partial "::error::The patch changes file modes"
}

@test "validate-lint-patch rejects a change that turns a file into a symlink" {
  rm "$repo/docs/a.md"
  ln -s README.md "$repo/docs/a.md"
  make_patch
  validate
  assert_failure
  assert_output --partial "::error::The patch adds or deletes files"
}

@test "validate-lint-patch rejects a change to a symlink" {
  rm "$repo/link.md"
  ln -s docs/a.md "$repo/link.md"
  make_patch
  validate
  assert_failure
  assert_output --partial "::error::"
}

@test "validate-lint-patch rejects a rename" {
  git -C "$repo" mv docs/a.md docs/b.md
  make_patch --cached -M
  validate
  assert_failure
  assert_output --partial "::error::The patch renames or copies files"
}

@test "validate-lint-patch rejects a new file" {
  printf 'new\n' > "$repo/new.md"
  git -C "$repo" add -N new.md
  make_patch
  validate
  assert_failure
  assert_output --partial "::error::The patch adds or deletes files"
}

@test "validate-lint-patch rejects a target below a symlinked directory" {
  printf 'two\n' >> "$repo/docs/a.md"
  make_patch
  mv "$repo/docs" "$repo/realdocs"
  ln -s realdocs "$repo/docs"
  validate
  assert_failure
  assert_output --partial "::error::The patch touches docs/a.md through the symlink docs"
}

@test "validate-lint-patch rejects a hand-written deletion through /dev/null" {
  cat > "$patch_file" <<'PATCH'
diff --git a/README.md b/README.md
--- a/README.md
+++ /dev/null
@@ -1 +0,0 @@
-one
PATCH
  validate
  assert_failure
  assert_output --partial "::error::The patch adds or deletes files through /dev/null"
}

@test "validate-lint-patch rejects a hand-written rename without mode lines" {
  cat > "$patch_file" <<'PATCH'
diff --git a/README.md b/docs/a.md
--- a/README.md
+++ b/docs/a.md
@@ -1 +1 @@
-one
+two
PATCH
  validate
  assert_failure
  assert_output --partial "::error::The patch header paths differ"
}

@test "validate-lint-patch accepts a modification of a file with a Git-quoted name" {
  printf 'one\n' > "$repo/docs/é.md"
  git -C "$repo" add -A
  git -C "$repo" commit -q -m "quoted"
  printf 'two\n' >> "$repo/docs/é.md"
  make_patch
  validate
  assert_success
  assert_output "ok"
}

@test "validate-lint-patch accepts an existing file named docs/dev/null" {
  mkdir -p "$repo/docs/dev"
  printf 'one\n' > "$repo/docs/dev/null"
  git -C "$repo" add -A
  git -C "$repo" commit -q -m "add docs/dev/null"
  printf 'two\n' >> "$repo/docs/dev/null"
  make_patch
  validate
  assert_success
  assert_output "ok"
}

@test "validate-lint-patch rejects a change under the reserved trusted path" {
  mkdir -p "$repo/trusted"
  printf 'one\n' > "$repo/trusted/a.sh"
  git -C "$repo" add -A
  git -C "$repo" commit -q -m "trusted"
  printf 'two\n' >> "$repo/trusted/a.sh"
  make_patch
  validate
  assert_failure
  assert_output --partial "::error::The patch touches the reserved path trusted/a.sh"
}
