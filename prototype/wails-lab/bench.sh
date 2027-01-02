#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

mode="${1:-}"
case "$mode" in
  list | canvas | resources) ;;
  *)
    echo "usage: ./bench.sh list|canvas|resources" >&2
    exit 64
    ;;
esac

if [ "$(uname -s)" = Darwin ]; then
  export CGO_CFLAGS="-mmacosx-version-min=13.0" CGO_LDFLAGS="-mmacosx-version-min=13.0"
  if [ "$mode" != resources ]; then
    system_profiler SPDisplaysDataType | sed -n 's/^ *UI Looks like: /display: /p'
  fi
fi

[ -d node_modules ] || bun install --frozen-lockfile
bun run build
go build -tags production,private_mac_apis -trimpath -buildvcs=false -o bin/bench ./bench/cmd/bench
exec bin/bench "$mode"
