#!/usr/bin/env bash
# Runs the local stack: TimescaleDB (Docker), the engine and the brain.
# Keys come from the environment or .env, all optional: COINGECKO_API_KEY,
# HELIUS_API_KEY, ANTHROPIC_API_KEY. The database's password and the owner's
# token are Compose's (its `secrets` service) unless set here.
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

docker compose -p matrioshka up -d --wait db
kept() { docker compose -p matrioshka exec -T db cat "/secrets/$1"; }
if [ -z "${MB_DB_PASSWORD:-}" ]; then MB_DB_PASSWORD="$(kept db_password)"; fi
if [ -z "${MB_OWNER_TOKEN:-}" ]; then MB_OWNER_TOKEN="$(kept owner_token)"; fi
export MB_DB_PASSWORD MB_OWNER_TOKEN
PORT="${MB_DB_PORT:-5440}"
export DATABASE_URL="postgres://mb:${MB_DB_PASSWORD}@127.0.0.1:${PORT}/${MB_DB_NAME:-matrioshka}"
export MB_DATA_DIR="${MB_DATA_DIR:-data}"
export MB_ENGINE_SOCKET="${MB_ENGINE_SOCKET:-$MB_DATA_DIR/engine.sock}"
# The engine's trading journal (the brain tails it), model artifacts, and
# the kill file: creating it stops new entries until it is removed.
export MB_JOURNAL_DIR="${MB_JOURNAL_DIR:-$MB_DATA_DIR/journal}"
export MB_MODELS_DIR="${MB_MODELS_DIR:-$MB_DATA_DIR/models}"
export MB_KILL_FILE="${MB_KILL_FILE:-$MB_DATA_DIR/KILL}"
export MB_API_ADDR="${MB_API_ADDR:-127.0.0.1:4361}"
if [ -d web/dist ]; then export MB_WEB_DIR="${MB_WEB_DIR:-web/dist}"; fi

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
