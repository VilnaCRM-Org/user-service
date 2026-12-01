#!/usr/bin/env bash
# Prints the next release tag and the previous one, derived from Conventional Commits.
#
#   next=vX.Y.Z
#   previous=vA.B.C   (or "none" when no semver tag exists)
#
# Prints nothing and exits 0 when no commit since the previous tag is releasable.
# The previous tag is the highest semver tag, not the latest one reachable from HEAD,
# so an orphan tag that is not on the branch is still honoured.
set -euo pipefail

semver_re='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
breaking_re='^[A-Za-z]+(\([^)]*\))?!:'
feat_re='^feat(\([^)]*\))?:'
fix_re='^(fix|perf)(\([^)]*\))?:'
footer_re='^BREAKING[ -]CHANGE:'

previous=$(git tag -l 'v*' --sort=-v:refname | grep -E "$semver_re" | head -n 1 || true)

if [ -n "$previous" ]; then
  # A tag with no common ancestor (unrelated history) counts every commit on HEAD.
  if base=$(git merge-base "$previous" HEAD); then
    range="${base}..HEAD"
  else
    range=HEAD
  fi
  version=${previous#v}
else
  previous=none
  range=HEAD
  version=0.0.0
fi

level=0 # 0 none, 1 patch, 2 minor, 3 major
while IFS= read -r -d '' message; do
  # Every record after the first starts with the newline that ends the previous one.
  message=${message#$'\n'}
  subject=${message%%$'\n'*}

  if [[ $subject =~ $breaking_re ]]; then
    level=3
  elif [[ $subject =~ $feat_re ]]; then
    [ "$level" -lt 2 ] && level=2
  elif [[ $subject =~ $fix_re ]]; then
    [ "$level" -lt 1 ] && level=1
  fi

  while IFS= read -r line; do
    if [[ $line =~ $footer_re ]]; then
      level=3
    fi
  done <<< "$message"
done < <(git log --format=%B%x00 "$range")

[ "$level" -gt 0 ] || exit 0

IFS=. read -r major minor patch <<< "$version"
case $level in
  3) major=$((major + 1)); minor=0; patch=0 ;;
  2) minor=$((minor + 1)); patch=0 ;;
  1) patch=$((patch + 1)) ;;
esac

echo "next=v${major}.${minor}.${patch}"
echo "previous=${previous}"
