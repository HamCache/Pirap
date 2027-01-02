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

while read -r merge line part others; do
  [[ -n "$merge" ]] || continue
  name="$(git log -1 --format='%h %s' "$merge")"
  if [[ -n "$others" ]] || ! git merge-base --is-ancestor "$line" "$part"; then
    fail "rebase the part onto ${branch} before its merge: ${name}"
  fi
  [[ "$(git rev-parse "$merge^{tree}")" == "$(git rev-parse "$part^{tree}")" ]] || fail "a merge holds changes of its own: ${name}"
done <<< "$(git rev-list --merges --parents "$base"..HEAD)"
echo "branch-check: ${branch} is rebased onto ${base}"
