#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

step() {
  echo "check: $*"
  "$@"
}

run_tests() {
  step python3 -B tasks/run_tests.py "$@" --all-features --locked
}

on_any_system() {
  step cargo fmt --all --check
  step python3 -B tasks/branch_check_test.py
  step python3 -B tasks/ci_scope_test.py
  step python3 -B tasks/licences_test.py
  step python3 -B tasks/perf_test.py
  step python3 -B tasks/run_tests_test.py
  step cargo deny --all-features --locked check licenses bans sources
}

on_macos() {
  step python3 -B tasks/dev_app_test.py
  step cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
}

build_site() {
  (cd docs && step bun install --frozen-lockfile && step bun run build)
}

places_of_files() {
  local test="${CARGO_TARGET_DIR:-target}/places-of-files"
  mkdir -p "$(dirname "$test")"
  CARGO_MANIFEST_DIR="$PWD/e2e" step rustc --edition 2024 --test e2e/tests/folders.rs -o "$test"
  step "$test" --quiet
}

needs_the_window=(pirap pirap-components pirap-e2e pirap-icons pirap-text pirap-themes pirap-ui pirap-webview)
part="${1:-all}"
case "$part" in
  all)
    on_any_system
    on_macos
    build_site
    run_tests --workspace
    ;;
  docs)
    places_of_files
    build_site
    ;;
  quick) on_any_system ;;
  app) run_tests "${needs_the_window[@]/#/--package=}" ;;
  core)
    on_macos
    run_tests --workspace "${needs_the_window[@]/#/--exclude=}"
    ;;
  *)
    echo "check: there is no part '${part}', use docs, quick, app or core" >&2
    exit 2
    ;;
esac
echo "check: ${part} passed"
