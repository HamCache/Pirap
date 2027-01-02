#!/usr/bin/env bash
set -euo pipefail

app="$1"
picture="$2"
seconds="${3:-12}"
mkdir -p "$(dirname "$picture")"

"$app" > "$picture.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
sleep "$seconds"

if ! kill -0 "$pid" 2>/dev/null; then
  echo "open: $app stopped within $seconds seconds"
  cat "$picture.log"
  exit 1
fi

case "$(uname -s)" in
  Darwin) screencapture -x "$picture" ;;
  Linux) import -window root "$picture" ;;
  *) powershell -NoProfile -File "$(dirname "$0")/picture.ps1" "$picture" ;;
esac
echo "open: $app ran for $seconds seconds, picture at $picture"
