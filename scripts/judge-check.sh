#!/usr/bin/env bash
# The README's quick start, checked end to end: a fresh clone of this commit
# in a throwaway folder, `docker compose up --build` there, checks against
# the running brain, then teardown. Exits non-zero, with the app's log, if
# anything fails.
#
# The brain runs the way a first-time user's would, as their own copy: no
# community token, a CoinGecko key and no Solana key, and no password or
# owner's token chosen (Compose makes them up and must never print them). Its CoinGecko (and Jupiter) is mb-fakes, built and run on this
# machine and reached from the container as host.docker.internal, so no key
# is needed and no credits are spent.
#
# It runs as its own Compose project (default `mbjudge`) on spare ports and
# removes only that project's containers and volumes; it refuses the
# development project's name. Only committed work is checked (the clone).
#
#   bash scripts/judge-check.sh
#
# MB_JUDGE_PROJECT, MB_JUDGE_APP_PORT (default: the first free port from
# 4391), MB_JUDGE_DB_PORT (from 5491), MB_JUDGE_FAKES_BIND (where mb-fakes
# listens: 127.0.0.1, or on Linux the Docker bridge's address); MB_JUDGE_KEEP=1 leaves the stack running for a look
# (stop it with `docker compose -p mbjudge down -v` in the printed folder).
# Needs Docker with Compose and buildx, cargo, git, curl, jq and openssl.
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
project="${MB_JUDGE_PROJECT:-mbjudge}"
# The first port from $1 up that nothing on this machine listens on.
free_port() {
  local p=$1
  while [ "$p" -lt $(($1 + 100)) ]; do
    if ! (exec 3<> "/dev/tcp/127.0.0.1/$p") 2> /dev/null; then
      echo "$p"
      return
    fi
    p=$((p + 1))
  done
  echo "judge-check: no free port from $1" >&2
  exit 2
}
app_port="${MB_JUDGE_APP_PORT:-$(free_port 4391)}"
db_port="${MB_JUDGE_DB_PORT:-$(free_port 5491)}"
case "$project" in
  matrioshka | matrioshka-brain | "")
    echo "judge-check: refusing project name '$project' (that's the development stack)" >&2
    exit 2
    ;;
esac
for tool in docker cargo git curl jq openssl; do
  command -v "$tool" > /dev/null || { echo "judge-check: needs $tool" >&2; exit 2; }
done
if ! docker buildx version > /dev/null 2>&1; then
  echo "judge-check: needs Docker's buildx plugin (the Dockerfile uses BuildKit's build caches)." >&2
  echo "  Docker Desktop includes it; with Homebrew: brew install docker-buildx (then see its note on cliPluginsExtraDirs)." >&2
  exit 2
fi

t0=$(date +%s)
say() { printf '[%4ss] %s\n' "$(($(date +%s) - t0))" "$*"; }
fail() {
  say "FAIL: $*"
  exit 1
}

work="$(mktemp -d "${TMPDIR:-/tmp}/mb-judge.XXXXXX")"
fakes_pid=
compose() { (cd "$work/repo" && docker compose -p "$project" -f docker-compose.yml -f "$work/judge.override.yml" "$@"); }
cleanup() {
  code=$?
  if [ "$code" != 0 ] && [ -f "$work/judge.override.yml" ]; then
    echo "---- app log (last 80 lines) ----" >&2
    compose logs --no-color --tail 80 app >&2 || true
  fi
  if [ "${MB_JUDGE_KEEP:-0}" = 1 ]; then
    say "kept: project $project in $work/repo (app on http://127.0.0.1:$app_port)"
  else
    if [ -f "$work/judge.override.yml" ]; then
      compose down -v --remove-orphans > /dev/null 2>&1 || true
    fi
    rm -rf "$work"
  fi
  if [ -n "$fakes_pid" ]; then kill "$fakes_pid" 2> /dev/null || true; fi
  exit "$code"
}
trap cleanup EXIT

commit="$(git -C "$repo" rev-parse HEAD)"
if [ -n "$(git -C "$repo" status --porcelain --untracked-files=no)" ]; then
  say "note: uncommitted changes aren't checked (the clone is of $commit)"
fi
git clone --quiet "$repo" "$work/repo"
git -C "$work/repo" -c advice.detachedHead=false checkout --quiet "$commit"
say "cloned ${commit:0:12} into $work/repo"

# The fakes, on this machine. Docker Desktop (macOS) forwards
# host.docker.internal to the host's localhost, so they listen on
# 127.0.0.1. On Linux (Docker Engine) host.docker.internal is the bridge's
# address on the host, so they listen there instead (MB_JUDGE_FAKES_BIND
# overrides either).
fakes_bind="${MB_JUDGE_FAKES_BIND:-}"
if [ -z "$fakes_bind" ]; then
  if [ "$(uname -s)" = Linux ]; then
    fakes_bind="$(docker network inspect bridge --format '{{range .IPAM.Config}}{{.Gateway}}{{end}}' 2> /dev/null || true)"
    [ -n "$fakes_bind" ] || fail "couldn't read the Docker bridge's address (set MB_JUDGE_FAKES_BIND)"
  else
    fakes_bind=127.0.0.1
  fi
fi
(cd "$repo" && cargo build --quiet --release -p mb-fakes --bin mb-fakes)
fakes_bin="${CARGO_TARGET_DIR:-$repo/target}/release/mb-fakes"
"$fakes_bin" --bind "$fakes_bind" > "$work/fakes.json" &
fakes_pid=$!
for _ in $(seq 1 50); do [ -s "$work/fakes.json" ] && break; sleep 0.1; done
[ -s "$work/fakes.json" ] || fail "mb-fakes printed no addresses"
# The container reaches them as host.docker.internal, whatever they bound.
in_docker() { jq -r ".$1" "$work/fakes.json" | sed -E 's#//[^/:]+:#//host.docker.internal:#'; }
say "fakes up: CoinGecko and Jupiter on this machine ($fakes_bind)"

# The quick start's .env, with made-up values (the key goes to the fakes).
{
  echo "COINGECKO_API_KEY=judge-check-not-a-key"
  echo "MB_APP_PORT=$app_port"
  echo "MB_DB_PORT=$db_port"
  echo "MB_GIT_COMMIT=$commit"
} > "$work/repo/.env"
# Test-only addresses (never in docker-compose.yml itself).
cat > "$work/judge.override.yml" << EOF
services:
  app:
    extra_hosts:
      - "host.docker.internal:host-gateway"
    environment:
      MB_COINGECKO_URL: $(in_docker coingecko)
      MB_COINGECKO_WS_URL: $(in_docker coingecko_ws)
      MB_JUPITER_URL: $(in_docker jupiter)
      MB_BACKFILL_RPM: "0"
      MB_HOT_MIN_RESERVE_USD: "1000"
EOF

say "docker compose up --build (the first build takes a while)"
compose up -d --build --wait --wait-timeout 600 > "$work/up.log" 2>&1 || {
  tail -40 "$work/up.log" >&2
  fail "docker compose up"
}
api="http://127.0.0.1:$app_port"
say "up: $api"

get() { curl -fsS --max-time 10 "$api$1"; }
mcp() { # mcp <json> [token]
  local auth=()
  if [ -n "${2:-}" ]; then auth=(-H "Authorization: Bearer $2"); fi
  curl -fsS --max-time 10 -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
    ${auth[@]+"${auth[@]}"} -d "$1" "$api/mcp"
}
wait_for() { # wait_for <secs> <what> <command…>: until the command succeeds
  local secs=$1 what=$2
  shift 2
  for _ in $(seq 1 "$secs"); do
    if "$@" > /dev/null 2>&1; then return 0; fi
    sleep 1
  done
  fail "timed out after ${secs}s waiting for $what"
}

# 1. Status: the engine is connected and Solana says why it's off.
wait_for 90 "the engine to connect" sh -c "curl -fsS '$api/api/status' | jq -e '.engine.connected == true'"
st="$(get /api/status)"
echo "$st" | jq -e '.feeds.solana_ws.state == "idle" and (.feeds.solana_ws.detail | test("HELIUS_API_KEY"))' > /dev/null ||
  fail "status doesn't say Solana needs a key: $(echo "$st" | jq -c .feeds.solana_ws)"
echo "$st" | jq -e '.limits | any(test("HELIUS_API_KEY"))' > /dev/null || fail "status.limits doesn't name the Solana key"
say "status ok: version $(echo "$st" | jq -r .version), engine connected, Solana: $(echo "$st" | jq -r .feeds.solana_ws.detail)"

# 2. The universe: the pool CoinGecko (the fake) lists.
wait_for 120 "the universe to list a pool" sh -c "curl -fsS '$api/api/universe' | jq -e '.pools | length > 0'"
say "pools ok: $(get /api/universe | jq -r '.pools | length') tracked, e.g. $(get /api/universe | jq -r '.pools[0].name // .pools[0].address')"

# 3. The web app.
get / | grep -i '<html' > /dev/null || fail "the web app isn't served at /"
say "web app ok"

# 4. MCP: initialize, the tool list, and status (read without a key).
init="$(mcp '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"judge-check","version":"1"}}}')"
echo "$init" | jq -e '.result.serverInfo.name == "matrioshka-brain"' > /dev/null || fail "MCP initialize: $init"
tools="$(mcp '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | jq -c '[.result.tools[].name]')"
echo "$tools" | jq -e '.[:4] == ["status","find","describe","run"] and (index("wallets") != null)' > /dev/null || fail "MCP tools: $tools"
say "MCP ok: $(echo "$init" | jq -r .result.protocolVersion), tools $tools"

# 4b. Someone's own copy: no token anywhere, open to this computer with no
#     login, closed to other names and other sites' pages.
site() { curl -fsS --max-time 10 "$@" "$api/site.js" | sed -E 's/^window\.__MB_SITE__ = //; s/;$//'; }
site | jq -e '.setup == "own" and .open == true and .token == null and .badge == null' > /dev/null || fail "site.js: $(site)"
site | jq -e '[.missing[].key] | (index("HELIUS_API_KEY") != null) and (index("COINGECKO_API_KEY") == null)' > /dev/null ||
  fail "site.js doesn't say which keys are missing: $(site)"
site -H 'Host: rebound.example' | jq -e '.open == false and (.missing | length) == 0' > /dev/null || fail "another name was let in as the owner"
code() { curl -sS --max-time 10 -o /dev/null -w '%{http_code}' "$@"; }
new_key=(-X POST -H 'Content-Type: application/json' -d '{"name":"judge"}' "$api/api/community/dev/keys")
[ "$(code -H "Origin: $api" "${new_key[@]}")" = 200 ] || fail "the owner couldn't make a developer key with no login"
[ "$(code -H 'Origin: https://evil.example' "${new_key[@]}")" = 403 ] || fail "another site's page could write"
[ "$(code -H 'Host: rebound.example' "${new_key[@]}")" = 403 ] || fail "a rebound name could write"
[ "$(code "$api/api/community/stakers")" = 404 ] || fail "stakers answered with no token"
get /api/community/badge | jq -e '.enabled == false' > /dev/null || fail "a badge with no token"
[ "$(code -X POST -H "Origin: $api" -H 'Content-Type: application/json' -d '{"engaged":false}' "$api/api/kill")" = 401 ] ||
  [ "$(code -X POST -H "Origin: $api" -H 'Content-Type: application/json' -d '{"engaged":false}' "$api/api/kill")" = 403 ] ||
  fail "the kill switch opened without the owner's token"
made="$(compose exec -T app cat /secrets/owner_token /secrets/db_password)"
[ "$(printf '%s\n' "$made" | wc -l | tr -d ' ')" = 2 ] || fail "Compose didn't make the password and the token"
compose logs --no-color > "$work/logs.txt" 2>&1
printf '%s\n' "$made" > "$work/made.txt"
if grep -qFf "$work/made.txt" "$work/logs.txt"; then fail "a made-up secret is in the logs"; fi
rm -f "$work/made.txt" "$work/logs.txt"
say "own copy ok: open here, closed to other names and sites, no token, secrets kept out of the logs"

# 5. An agent key from the CLI inside the container (the README's step),
#    then MCP status with it.
key="$(compose exec -T app mb --json keys create judge-check --scope read | jq -r .token)"
[ -n "$key" ] && [ "$key" != null ] || fail "mb keys create gave no token"
who="$(mcp '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status","arguments":{}}}' "$key" |
  jq -r '.result.structuredContent.you | "\(.who) \(.scope)"')"
[ "$who" = "agent:judge-check read" ] || fail "MCP status with the agent key: $who"
say "agent key ok: MCP status as '$who'"

# 6. The screen (it runs a minute or so after start): without Solana the
#    LP rule says it needs a Solana RPC key, not that the pool failed it.
find_candidates='{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"find","arguments":{"kind":"candidates"}}}'
lp_says_solana() {
  mcp "$find_candidates" | jq -e '.result.structuredContent.items[0].failed
    | any(.rule == "lp_burned" and (.reason | test("needs a Solana RPC key")))'
}
wait_for 240 "a screen whose LP rule says it needs a Solana key" lp_says_solana
say "screen ok: $(mcp "$find_candidates" | jq -r '.result.structuredContent.items[0].failed[] | select(.rule == "lp_burned") | "\(.rule): \(.reason)"')"

say "PASS: fresh clone → docker compose up → status, pools, web app, MCP, own copy, agent key, screen"
