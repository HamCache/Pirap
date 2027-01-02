#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

step() {
  echo "check: $*"
  "$@"
}

step python3 -B tasks/branch_check_test.py
step tasks/packages-check.sh
cd docs
step bun install --frozen-lockfile
step bun run build
echo "check: passed"
