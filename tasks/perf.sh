#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

work="$(mktemp -d "${TMPDIR:-/tmp}/pirap-perf.XXXXXX")"
trap 'rm -rf "${work:?}"' EXIT

built="${CARGO_TARGET_DIR:-target}/release"
mkdir -p target/perf

measure_the_session() {
  cargo build --release --locked --quiet -p pirap-e2e --example perf || return 1
  local perf="$built/examples/perf"
  "$perf" make "$work" && "$perf" measure "$work"
}

measure_the_window() {
  if ! grep -q '^perf = ' packages/pirap/Cargo.toml; then
    echo "perf: the app has no 'perf' feature yet, so no row of the window is measured" >&2
    return 1
  fi
  cargo build --release --locked --quiet -p pirap --features perf || return 1
  PIRAP_DATA_DIR="$work/app" "$built/pirap" --perf "$work/workspace" "$work/requests"
}

measure_the_session >target/perf/session.json || echo "perf: the session was not measured" >&2
measure_the_window >target/perf/window.json || echo "perf: not every row of the window was measured" >&2

python3 -B tasks/perf.py target/perf/report.json target/perf/session.json target/perf/window.json
