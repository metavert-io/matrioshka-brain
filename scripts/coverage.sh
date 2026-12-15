#!/usr/bin/env bash
# Line coverage of the workspace's tests, summary only. For information in
# each phase's wrap-up; not a gate.
#
# Needs cargo-llvm-cov:
#   rustup component add llvm-tools-preview && cargo install cargo-llvm-cov --locked
# Store tests (and the calibration test that stores evidence) run only when
# MB_TEST_DATABASE_URL points at a disposable database, as in CI.
set -euo pipefail
cd "$(dirname "$0")/.."
if ! cargo llvm-cov --version >/dev/null 2>&1; then
  echo "cargo-llvm-cov is not installed:" >&2
  echo "  rustup component add llvm-tools-preview && cargo install cargo-llvm-cov --locked" >&2
  exit 1
fi
if [ -z "${MB_TEST_DATABASE_URL:-}" ]; then
  echo "note: MB_TEST_DATABASE_URL not set; database tests are skipped, so store code reads low" >&2
fi
# Benches, examples and the smoke harness are not unit-tested code.
cargo llvm-cov --workspace --summary-only \
  --ignore-filename-regex '(benches|examples|crates/fakes/src/bin)/' "$@"
