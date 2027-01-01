#!/usr/bin/env bash
set -euo pipefail

fail() {
  echo "release-check: $1" >&2
  exit 1
}

version="${1:-}"
[[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] ||
  fail "give a version such as 0.1.0, without the leading v"

[[ -f Cargo.toml ]] || fail "there is no Cargo.toml yet, so there is no app to release"
metadata="$(cargo metadata --no-deps --format-version 1 --quiet)" || fail "cargo cannot read Cargo.toml"
others="$(jq -r --arg version "$version" '[.packages[] | select(.version != $version) | "\(.name) \(.version)"] | join(", ")' <<<"$metadata")"
[[ -z "$others" ]] || fail "every crate must have version ${version}, but these do not: ${others}"

unlicensed="$(jq -r '[.packages[] | select(.license != "MIT OR Apache-2.0") | .name] | join(", ")' <<<"$metadata")"
[[ -z "$unlicensed" ]] || fail "every crate must have license \"MIT OR Apache-2.0\", but these do not: ${unlicensed}"

heading="$(grep -m 1 -E '^## \[[0-9]' CHANGELOG.md || true)"
[[ "$heading" =~ ^"## [${version}] - "([0-9]{4}-[0-9]{2}-[0-9]{2})$ ]] ||
  fail "the first version in CHANGELOG.md must be '## [${version}] - YYYY-MM-DD', not '${heading}'"
date="${BASH_REMATCH[1]}"
jq -en --arg date "$date" '$date | strptime("%Y-%m-%d") | mktime | strftime("%Y-%m-%d") == $date' >/dev/null 2>&1 ||
  fail "${date} in CHANGELOG.md is not a real date"
[[ "$(grep -cF "## [${version}]" CHANGELOG.md)" -eq 1 ]] || fail "CHANGELOG.md has more than one section for ${version}"

notes="$(awk -v heading="$heading" '$0 == heading { found = 1; next } /^## \[|^\[[^]]+\]: / { found = 0 } found' CHANGELOG.md)"
grep -qE '^[^#[:space:]]' <<<"$notes" || fail "the CHANGELOG.md section for ${version} lists no change"

git rev-parse --verify --quiet "refs/tags/v${version}" >/dev/null && fail "the tag v${version} already exists"

latest="$(git tag --list 'v[0-9]*' --sort=-version:refname | head -n 1)"
if [[ -n "$latest" ]]; then
  newest="$(printf '%s\n%s\n' "${latest#v}" "$version" | sort -V | tail -n 1)"
  [[ "$newest" == "$version" ]] || fail "${version} is older than ${latest}"
fi

printf '%s\n' "$notes"
