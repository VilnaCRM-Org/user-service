#!/usr/bin/env bash
# Validates the lint fix patch produced by the untrusted "lint" job before a privileged
# workflow applies it (#478). Lint fixes may only modify the content of existing regular files.
#
# Usage: validate-lint-patch.sh <patch-file> <repo-dir>
# Prints "empty" for an empty patch and "ok" for a valid one. Exits 1 with an ::error::
# message for anything else.
set -euo pipefail

fail() {
  echo "::error::$*"
  exit 1
}

patch="${1:-}"
repo="${2:-}"
[ -n "$patch" ] && [ -n "$repo" ] || fail "Usage: validate-lint-patch.sh <patch-file> <repo-dir>"
[ -f "$patch" ] && [ ! -L "$patch" ] || fail "The patch is not a regular file"
[ -d "$repo" ] || fail "The repository directory does not exist"
patch="$(realpath "$patch")"
repo="$(realpath "$repo")"

if [ ! -s "$patch" ]; then
  echo "empty"
  exit 0
fi

head -n 1 "$patch" | grep -q '^diff --git ' || fail "The patch is not a git diff"
if grep -Eq '^(old mode|new mode) ' "$patch"; then
  fail "The patch changes file modes"
fi
if grep -Eq '^(new file mode|deleted file mode) ' "$patch"; then
  fail "The patch adds or deletes files"
fi
if grep -Eq '^(rename|copy) (from|to) |^(dis)?similarity index ' "$patch"; then
  fail "The patch renames or copies files"
fi
if grep -E '^index [0-9a-f]+\.\.[0-9a-f]+ [0-9]+$' "$patch" | grep -Evq ' 100(644|755)$'; then
  fail "The patch touches a symlink or another special file mode"
fi

if grep -Eq '^(---|\+\+\+) /dev/null' "$patch"; then
  fail "The patch adds or deletes files through /dev/null"
fi
# In every file header the old and the new path must be the same file.
# Git C-quotes a path with special characters ("a/x\ty") the same way on both sides, so the
# prefix is removed inside the quotes and the still-quoted paths are compared.
mismatch="$(awk '
  function strip(path, side) {
    if (substr(path, 1, 3) == "\"" side "/") { return "\"" substr(path, 4) }
    if (substr(path, 1, 2) == side "/") { return substr(path, 3) }
    return path
  }
  /^diff --git / { header = 1; old = ""; next }
  /^@@ |^GIT binary patch/ { header = 0 }
  header && /^--- / { old = strip(substr($0, 5), "a") }
  header && /^\+\+\+ / {
    new = strip(substr($0, 5), "b")
    if (old != new) { print new; exit }
  }
' "$patch")"
[ -z "$mismatch" ] || fail "The patch header paths differ for $mismatch (rename or copy)"

check_path() {
  local path="$1" lower current part
  lower="${path,,}"
  case "$lower" in
    /*) fail "The patch uses the absolute path $path" ;;
    .git | .git/* | */.git | */.git/*) fail "The patch touches $path inside .git" ;;
    .github/workflows | .github/workflows/*) fail "The patch touches the workflow file $path" ;;
    trusted | trusted/*) fail "The patch touches the reserved path $path" ;;
  esac
  current="$repo"
  local -a parts
  # NUL-terminated so that a newline inside a file name survives the split.
  IFS=/ read -r -d '' -a parts < <(printf '%s\0' "$path")
  for part in "${parts[@]}"; do
    case "$part" in
      '' | . | ..) fail "The patch uses the unsafe path $path" ;;
    esac
    current="$current/$part"
    [ ! -L "$current" ] || fail "The patch touches $path through the symlink $part"
  done
  [ -f "$repo/$path" ] || fail "The patch targets $path, which is not an existing file"
}

count=0
while IFS= read -r -d '' record; do
  path="${record#*$'\t'}"
  path="${path#*$'\t'}"
  check_path "$path"
  count=$((count + 1))
done < <(git -C "$repo" apply --numstat -z "$patch")
[ "$count" -gt 0 ] || fail "The patch does not modify any file"

git -C "$repo" apply --check "$patch" || fail "The patch does not apply cleanly"
echo "ok"
