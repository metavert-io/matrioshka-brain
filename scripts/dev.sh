#!/usr/bin/env bash
# Runs the local stack: TimescaleDB (Docker), the engine and the brain.
# Needs in the environment: COINGECKO_API_KEY, MB_DB_PASSWORD, and optionally
# HELIUS_API_KEY (live Solana state) and MB_OWNER_TOKEN (owner actions).
# Ctrl-C stops the engine and the brain; the database keeps running.
set -euo pipefail
cd "$(dirname "$0")/.."
# A local .env (see .env.example) is loaded if present; the environment wins.
if [ -f .env ]; then
  while IFS='=' read -r k v; do
    case "$k" in ''|\#*) continue ;; esac
    v="${v%%#*}"; v="${v%"${v##*[![:space:]]}"}"
    [ -n "$v" ] && [ -z "${!k:-}" ] && export "$k=$v"
  done < .env
fi

: "${COINGECKO_API_KEY:?set COINGECKO_API_KEY}"
: "${MB_DB_PASSWORD:?set MB_DB_PASSWORD}"
PORT="${MB_DB_PORT:-5440}"
export DATABASE_URL="postgres://mb:${MB_DB_PASSWORD}@127.0.0.1:${PORT}/matrioshka"
export MB_DATA_DIR="${MB_DATA_DIR:-data}"
export MB_ENGINE_SOCKET="${MB_ENGINE_SOCKET:-$MB_DATA_DIR/engine.sock}"
# The engine's trading journal (the brain tails it), model artifacts, and
# the kill file: creating it stops new entries until it is removed.
export MB_JOURNAL_DIR="${MB_JOURNAL_DIR:-$MB_DATA_DIR/journal}"
export MB_MODELS_DIR="${MB_MODELS_DIR:-$MB_DATA_DIR/models}"
export MB_KILL_FILE="${MB_KILL_FILE:-$MB_DATA_DIR/KILL}"
export MB_API_ADDR="${MB_API_ADDR:-127.0.0.1:4361}"
if [ -d web/dist ]; then export MB_WEB_DIR="${MB_WEB_DIR:-web/dist}"; fi

docker compose -p matrioshka up -d --wait db
cargo build --release -p mb-brain -p mb-engine -p mb-cli
mkdir -p "$MB_DATA_DIR/logs"

./target/release/mb-engine >>"$MB_DATA_DIR/logs/engine.log" 2>&1 &
ENGINE=$!
./target/release/mb-brain >>"$MB_DATA_DIR/logs/brain.log" 2>&1 &
BRAIN=$!
trap 'kill $BRAIN $ENGINE 2>/dev/null; wait' INT TERM EXIT
echo "brain on http://$MB_API_ADDR (pid $BRAIN), engine pid $ENGINE; logs in $MB_DATA_DIR/logs"
# Stop when either process exits (bash 3 has no `wait -n`).
while kill -0 "$BRAIN" 2>/dev/null && kill -0 "$ENGINE" 2>/dev/null; do sleep 2; done
