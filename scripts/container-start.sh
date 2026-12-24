#!/usr/bin/env bash
# Container entrypoint: starts TimescaleDB on 127.0.0.1 (created on first
# boot under $PGDATA), then the engine and the brain. If either stops, the
# rest are stopped and the container exits, so the platform restarts it.
# On SIGTERM the brain shuts down first (it stores open evidence and syncs
# the event log), then the engine, then the database.
#
# With MB_DB_HOST set (docker-compose.yml's `app` service sets it to `db`),
# the database is that server instead (port MB_DB_HOST_PORT, default 5432;
# user mb, database matrioshka, password MB_DB_PASSWORD) and none starts here.
#
# Needs: MB_DB_PASSWORD, or MB_DB_PASSWORD_FILE naming a file that holds it
# (Compose: the one its `secrets` service made); MB_OWNER_TOKEN_FILE likewise
# for the owner's token. Every other key is optional: the brain starts
# without them and says what each would turn on (.env.example).
#
# With MB_SIGNER_KEY set, mb-signer starts first (its socket, mandate and
# journal under $MB_DATA_DIR) and the key is removed from the environment
# before anything else starts: only the signer holds it. It signs nothing
# until the owner's mandate is written, and nothing at all unless the
# engine runs live (MB_LIVE=1) or the owner asks for the devnet run.
# MB_ANCHOR_KEY (the anchor key, Phase 8) goes to the signer the same way
# and is removed with it; there is no Keychain in the container, so the
# signer's Keychain lookup for it is off. With MB_ANCHOR_KEY alone (no
# MB_SIGNER_KEY) the signer starts anchor-only (MB_SIGNER_ANCHOR_ONLY=1):
# it holds the anchor key and no session key, so it signs anchors and
# nothing that could trade (the community edition seals this way).

# Percent-encodes $1 for a URL (RFC 3986: only unreserved characters kept;
# bytes, so UTF-8 comes out as its bytes), so a password with @ / : % etc.
# can't break DATABASE_URL.
urlencode() {
  local LC_ALL=C s=$1 out='' c i n
  for ((i = 0; i < ${#s}; i++)); do
    c=${s:i:1}
    case $c in
      [A-Za-z0-9._~-]) out+=$c ;;
      *)
        # The byte's value (some shells read bytes over 127 as negative).
        printf -v n '%d' "'$c"
        printf -v c '%%%02X' $((n & 255))
        out+=$c
        ;;
    esac
  done
  printf '%s' "$out"
}

# The brain's DATABASE_URL: password, host, port.
db_url() {
  local pw
  pw="$(urlencode "$1")"
  printf '%s' "postgres://mb:${pw}@$2:$3/matrioshka"
}

# Starts mb-signer ($MB_SIGNER_BIN, default mb-signer) when MB_SIGNER_KEY is
# set, handing it MB_SIGNER_KEY and MB_ANCHOR_KEY; with MB_ANCHOR_KEY alone,
# starts it anchor-only (MB_SIGNER_ANCHOR_ONLY=1, no session key). Waits for
# its socket ($MB_SIGNER_SOCKET); SIGNER is its pid, or empty. Then removes
# both keys from this shell, so nothing started after it (engine, brain)
# sees them.
start_signer() {
  SIGNER=
  if [ -n "${MB_SIGNER_KEY:-}" ]; then
    rm -f "$MB_SIGNER_SOCKET"
    MB_SIGNER_KEY="$MB_SIGNER_KEY" MB_ANCHOR_KEY="${MB_ANCHOR_KEY:-}" \
      MB_ANCHOR_KEYSTORE=none "${MB_SIGNER_BIN:-mb-signer}" &
    SIGNER=$!
    for _ in $(seq 1 50); do [ -S "$MB_SIGNER_SOCKET" ] && break; sleep 0.2; done
  elif [ -n "${MB_ANCHOR_KEY:-}" ]; then
    echo "MB_ANCHOR_KEY without MB_SIGNER_KEY: the signer starts anchor-only (no session key; it signs anchors and nothing else)" >&2
    rm -f "$MB_SIGNER_SOCKET"
    env -u MB_SIGNER_KEY MB_SIGNER_ANCHOR_ONLY=1 MB_ANCHOR_KEY="$MB_ANCHOR_KEY" \
      MB_ANCHOR_KEYSTORE=none "${MB_SIGNER_BIN:-mb-signer}" &
    SIGNER=$!
    for _ in $(seq 1 50); do [ -S "$MB_SIGNER_SOCKET" ] && break; sleep 0.2; done
  fi
  unset MB_SIGNER_KEY MB_ANCHOR_KEY
}

# Sets the variable $1 from the file ${1}_FILE names, when the variable is
# empty and the file can be read. Prints nothing.
from_file() {
  local file_var="${1}_FILE" v=
  if [ -z "${!1:-}" ] && [ -n "${!file_var:-}" ] && [ -r "${!file_var}" ]; then
    IFS= read -r v < "${!file_var}" || true
    export "$1=$v"
  fi
}

# Sourced (scripts/test_container_start.sh): only the functions above.
if [[ "${BASH_SOURCE[0]}" != "$0" ]]; then
  return 0
fi

set -euo pipefail
from_file MB_DB_PASSWORD
from_file MB_OWNER_TOKEN
: "${MB_DB_PASSWORD:?set MB_DB_PASSWORD}"
PGDATA="${PGDATA:-/data/pg}"
MB_DATA_DIR="${MB_DATA_DIR:-/data/mb}"
as_pg() { setpriv --reuid=postgres --regid=postgres --init-groups -- "$@"; }

mkdir -p "$MB_DATA_DIR"
DB_HOST="${MB_DB_HOST:-}"
if [ -n "$DB_HOST" ]; then
  DATABASE_URL="$(db_url "$MB_DB_PASSWORD" "$DB_HOST" "${MB_DB_HOST_PORT:-5432}")"
  export DATABASE_URL
else
  install -d -o postgres -g postgres -m 700 "$PGDATA"
  if [ ! -s "$PGDATA/PG_VERSION" ]; then
    echo "creating the database cluster in $PGDATA"
    pw=$(mktemp)
    printf '%s\n' "$MB_DB_PASSWORD" > "$pw"
    chown postgres "$pw"
    as_pg initdb -D "$PGDATA" -U mb --pwfile="$pw" --auth=scram-sha-256 --encoding=UTF8 --locale=C.UTF-8 > /dev/null
    rm -f "$pw"
    # Memory settings scale with the machine.
    mem_mb=$(( $(awk '/MemTotal/ {print $2}' /proc/meminfo) / 1024 ))
    cat >> "$PGDATA/postgresql.conf" <<EOF
listen_addresses = '127.0.0.1'
shared_preload_libraries = 'timescaledb'
timescaledb.telemetry_level = off
shared_buffers = $(( mem_mb / 4 ))MB
effective_cache_size = $(( mem_mb / 2 ))MB
maintenance_work_mem = 256MB
max_wal_size = 4GB
EOF
  fi
  as_pg pg_ctl -D "$PGDATA" -l "$PGDATA/server.log" -w -t 120 start
  export PGPASSWORD="$MB_DB_PASSWORD"
  if [ "$(psql -h 127.0.0.1 -U mb -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname = 'matrioshka'")" != 1 ]; then
    createdb -h 127.0.0.1 -U mb matrioshka
  fi
  unset PGPASSWORD
  DATABASE_URL="$(db_url "$MB_DB_PASSWORD" 127.0.0.1 5432)"
  export DATABASE_URL
fi
export MB_ENGINE_SOCKET="${MB_ENGINE_SOCKET:-$MB_DATA_DIR/engine.sock}"
# The engine's trading journal (the brain tails it), model artifacts, and
# the kill file: creating it stops new entries until it is removed.
export MB_JOURNAL_DIR="${MB_JOURNAL_DIR:-$MB_DATA_DIR/journal}"
export MB_MODELS_DIR="${MB_MODELS_DIR:-$MB_DATA_DIR/models}"
export MB_KILL_FILE="${MB_KILL_FILE:-$MB_DATA_DIR/KILL}"

export MB_SIGNER_SOCKET="${MB_SIGNER_SOCKET:-$MB_DATA_DIR/signer.sock}"
export MB_SIGNER_MANDATE="${MB_SIGNER_MANDATE:-$MB_DATA_DIR/mandate.json}"
export MB_SIGNER_JOURNAL="${MB_SIGNER_JOURNAL:-$MB_DATA_DIR/signer-journal.jsonl}"
start_signer

mb-engine &
ENGINE=$!
mb-brain &
BRAIN=$!

stop() {
  kill -TERM "$BRAIN" 2>/dev/null || true
  for _ in $(seq 1 25); do kill -0 "$BRAIN" 2>/dev/null || break; sleep 1; done
  kill -TERM "$ENGINE" 2>/dev/null || true
  wait "$ENGINE" 2>/dev/null || true
  if [ -n "$SIGNER" ]; then
    kill -TERM "$SIGNER" 2>/dev/null || true
    wait "$SIGNER" 2>/dev/null || true
  fi
  if [ -z "$DB_HOST" ]; then
    as_pg pg_ctl -D "$PGDATA" -m fast -w stop || true
  fi
}
trap 'stop; exit 0' TERM INT

# Wait for either process to end; then stop the rest and exit non-zero.
set +e
# Not the signer: if it stops, the brain stays up and says so (the Live
# view and the calibration gates show no signer; nothing can be signed).
wait -n "$ENGINE" "$BRAIN"
code=$?
echo "a process exited ($code); stopping"
stop
exit $(( code == 0 ? 1 : code ))
