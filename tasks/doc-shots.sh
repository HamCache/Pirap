#!/usr/bin/env bash
set -euo pipefail

fail() {
  echo "doc-shots: $1" >&2
  exit 1
}

cd "$(dirname "${BASH_SOURCE[0]}")/.."

pictures=(
  "workspace-open ws-found 1960x1300"
  "environment env-list 2560x1600"
  "env-import env-import 2560x1600"
  "env-export env-export-secret 2560x1600"
  "secret-save env-leak 2560x1600"
  "git-tracked env-tracked 2560x1600"
  "draft-conflict env-conflict 2560x1600"
  "branches branch-other 2560x1600"
  "commit git-changes 2560x1600"
  "commit-secret git-secret 2560x1600"
  "history hist-list 2560x1600"
  "settings set-history 2560x1600"
  "request req-ok 2560x1600"
  "variable req-card 2560x1600"
  "request-auth req-auth 2560x1600"
  "request-settings req-settings 2560x1600"
  "secret-host req-newhost 2560x1600"
  "script-tests req-answer-tests 2560x1600"
  "dev-network dev-network 2560x1600"
)

for tool in cwebp webpinfo; do
  command -v "$tool" >/dev/null || fail "${tool} is missing, so install it with: brew install webp"
done

screens="docs/public/screens"
work="$(mktemp -d "${TMPDIR:-/tmp}/pirap-doc-shots.XXXXXX")"
trap 'rm -rf "${work:?}"' EXIT

states="$(printf '%s\n' "${pictures[@]}" | awk '{ print $2 }' | paste -sd , -)"
TZ=UTC cargo run --locked --quiet -p pirap-ui --example shot -- "$work" "$states" light,dark en >/dev/null

for picture in "${pictures[@]}"; do
  read -r name state size <<<"$picture"
  for theme in light dark; do
    made="$work/${name}-${theme}.webp"
    cwebp -quiet -preset text -q 82 -m 6 -sharp_yuv "$work/${state}-${theme}-en.png" -o "$made"
    found="$(webpinfo "$made" | awk '$1 == "Width:" { width = $2 } $1 == "Height:" { print width "x" $2; exit }')"
    [[ "$found" == "$size" ]] || fail "the state ${state} is ${found}, not ${size}"
  done
done

for picture in "${pictures[@]}"; do
  read -r name _ <<<"$picture"
  for theme in light dark; do
    mv "$work/${name}-${theme}.webp" "$screens/${name}-${theme}.webp"
    echo "$screens/${name}-${theme}.webp"
  done
done
