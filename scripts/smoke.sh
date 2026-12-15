#!/usr/bin/env bash
# The two-process smoke run (crates/fakes/src/bin/mb-smoke.rs): builds
# mb-engine, mb-brain, mb and mb-smoke, then runs the engine and the brain
# against fake Solana and CoinGecko servers and a fresh database for about a
# minute. Exits non-zero, with both logs, if anything fails.
#
# Needs MB_SMOKE_DATABASE_URL: a TimescaleDB server where this user may
# create databases (the run makes its own and drops it). CI uses the
# workflow's service. Locally, with scripts/dev.sh's database running:
#   MB_SMOKE_DATABASE_URL="postgres://mb:$MB_DB_PASSWORD@127.0.0.1:5440/matrioshka" bash scripts/smoke.sh
#
# MB_SMOKE_PROFILE=debug builds faster; MB_SMOKE_SECS changes the length;
# MB_SMOKE_KEEP=1 keeps the run's folder.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${MB_SMOKE_DATABASE_URL:?set MB_SMOKE_DATABASE_URL (see the header of scripts/smoke.sh)}"
profile="${MB_SMOKE_PROFILE:-release}"
if [ "$profile" = release ]; then
  cargo build --release -p mb-engine -p mb-brain -p mb-cli -p mb-fakes --bins
else
  cargo build -p mb-engine -p mb-brain -p mb-cli -p mb-fakes --bins
fi
export MB_SMOKE_BIN_DIR="target/$profile"
exec "target/$profile/mb-smoke"
