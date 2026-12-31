#!/usr/bin/env bash
set -euo pipefail

fail() {
  echo "branch-check: $1" >&2
  exit 1
}

branch="${1:-}"
base="${2:-origin/main}"

[[ "$branch" =~ ^[a-z]+/[a-z0-9][a-z0-9._-]*$ ]] || fail "name the branch <type>/<name>, such as fix/<name>, not '${branch}'"
if git symbolic-ref -q HEAD > /dev/null; then
  [[ "$(git symbolic-ref --short HEAD)" == "$branch" ]] || fail "switch to ${branch} first"
fi
git merge-base --is-ancestor "$base" HEAD || fail "rebase ${branch} onto ${base} first"
[[ -z "$(git rev-list --merges "$base"..HEAD)" ]] || fail "${branch} has merge commits, so rebase it onto ${base}"
echo "branch-check: ${branch} is rebased onto ${base}"
