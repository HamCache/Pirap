#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

step() {
  echo "check: $*"
  "$@"
}

run_tests() {
  step cargo test "$@" --all-features --locked --quiet --no-fail-fast
}

on_any_system() {
  step cargo fmt --all --check
  step python3 -B scripts/licences_test.py
  step python3 -B scripts/perf_test.py
  step cargo deny --all-features --locked check licenses bans sources
}

on_macos() {
  step python3 -B scripts/dev_app_test.py
  step cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
}

needs_the_window=(pirap pirap-ui pirap-e2e)
part="${1:-all}"
case "$part" in
  all)
    on_any_system
    on_macos
    run_tests --workspace
    ;;
  quick) on_any_system ;;
  app) run_tests "${needs_the_window[@]/#/--package=}" ;;
  core)
    on_macos
    run_tests --workspace "${needs_the_window[@]/#/--exclude=}"
    ;;
  *)
    echo "check: there is no part '${part}', use quick, app or core" >&2
    exit 2
    ;;
esac
echo "check: ${part} passed"
