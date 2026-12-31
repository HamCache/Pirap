#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

step() {
  echo "check: $*"
  "$@"
}

step cargo fmt --all --check
step cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
step cargo test --workspace --all-features --locked --quiet --no-fail-fast
step python3 -B scripts/licences_test.py
step python3 -B scripts/dev_app_test.py
step python3 -B scripts/perf_test.py
step cargo deny --all-features --locked check licenses bans sources
echo "check: passed"
