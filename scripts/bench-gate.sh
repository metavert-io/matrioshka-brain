#!/usr/bin/env bash
# Benchmark regression gate: runs the Criterion benchmarks on a base commit
# and on the working tree, interleaved (base, head, base, head) on the same
# machine, and fails if a benchmark's best median got more than 20% slower
# and at least 10 ns slower (BENCH_FLOOR_NS; see scripts/bench_compare.py).
# Interleaving and taking the best of two keeps the gate steady on shared CI
# runners and busy machines.
#   scripts/bench-gate.sh <base-commit> [threshold, default 0.20]
set -euo pipefail
BASE="$1"
LIMIT="${2:-0.20}"
ROOT="$(git rev-parse --show-toplevel)"
WT="$(mktemp -d)/base"
# Base and head build into separate target directories: the crates have the
# same names, and a shared one can link head's code against base's build of
# a dependency. Criterion's results go to one shared place.
HEAD_TARGET="$ROOT/target"
BASE_TARGET="$ROOT/target/bench-base"
export CRITERION_HOME="$ROOT/target/criterion"
TIMES=(--warm-up-time 1 --measurement-time 3 --noplot)
# Package and bench target pairs.
BENCHES=("mb-contracts frames" "mb-engine apply" "mb-engine decide" "mb-features features")

run() { # dir, baseline name, target dir
  local dir="$1" name="$2"
  export CARGO_TARGET_DIR="$3"
  for pb in "${BENCHES[@]}"; do
    local pkg="${pb% *}" bench="${pb#* }"
    if [ -f "$dir/crates/${pkg#mb-}/benches/$bench.rs" ]; then
      local log
      log="$(mktemp)"
      if ! (cd "$dir" && cargo bench -q -p "$pkg" --bench "$bench" -- "${TIMES[@]}" --save-baseline "$name") > "$log" 2>&1; then
        echo "benchmark $pkg/$bench failed in $dir ($name):" >&2
        tail -40 "$log" >&2
        return 1
      fi
    fi
  done
}

git worktree add -q --detach "$WT" "$BASE"
trap 'git worktree remove --force "$WT"' EXIT
rm -rf "$CRITERION_HOME"
run "$WT" base1 "$BASE_TARGET"
run "$ROOT" head1 "$HEAD_TARGET"
run "$WT" base2 "$BASE_TARGET"
run "$ROOT" head2 "$HEAD_TARGET"
python3 "$ROOT/scripts/bench_compare.py" "$CRITERION_HOME" "$LIMIT" "${BENCH_FLOOR_NS:-10}"
