#!/usr/bin/env bash
set -euo pipefail

cd "${1:-$(dirname "${BASH_SOURCE[0]}")/..}"

failed=0

others="$(git ls-files -- '*package-lock.json' '*npm-shrinkwrap.json' '*yarn.lock' '*pnpm-lock.yaml')"
if [ -n "$others" ]; then
  echo "packages: use Bun, and remove these lock files:"
  echo "$others"
  failed=1
fi

while IFS= read -r lock; do
  folder="$(dirname "$lock")"
  echo "packages: $folder"
  (cd "$folder" && bun audit) || failed=1
done < <(git ls-files -- 'bun.lock' '*/bun.lock')

exit "$failed"
