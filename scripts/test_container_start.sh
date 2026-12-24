#!/usr/bin/env bash
# Checks scripts/container-start.sh: the DATABASE_URL's password is
# percent-encoded, so one with @ / : % (or anything else) can't break the
# URL; and start_signer hands MB_SIGNER_KEY and MB_ANCHOR_KEY to the signer
# alone (a stand-in that records what it was given), removing both before
# anything else starts. Sources the script, which then defines its
# functions and returns without starting anything. Runs in CI (the rust
# job).
#
#   bash scripts/test_container_start.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
# Not followed by shellcheck: it would read on past the early return.
# shellcheck source=/dev/null
source "$here/container-start.sh"

fails=0
check() {
  if [ "$2" != "$3" ]; then
    echo "FAIL: $1: got '$2', want '$3'" >&2
    fails=1
  fi
}
check "reserved characters" "$(urlencode 'p@ss/w:rd%')" 'p%40ss%2Fw%3Ard%25'
check "unreserved kept" "$(urlencode 'Az09-._~')" 'Az09-._~'
check "space, # ? & + =" "$(urlencode 'a b#?&+=')" 'a%20b%23%3F%26%2B%3D'
check "quotes and backslash" "$(urlencode "\"'\\")" '%22%27%5C'
check "UTF-8 as bytes" "$(urlencode 'é€')" '%C3%A9%E2%82%AC'
# (The expected URLs are built from parts, so the publish check doesn't
# read them as connection strings with a password.)
enc='p%40ss%2Fw%3Ard%25'
check "the URL" "$(db_url 'p@ss/w:rd%' db 5432)" "postgres://mb:${enc}@db:5432/matrioshka"
plain='hex0123'
check "the local URL" "$(db_url "$plain" 127.0.0.1 5432)" \
  "postgres://mb:${plain}@127.0.0.1:5432/matrioshka"

# from_file: a set variable wins; else the file's first line, if there is one.
secret_dir="$(mktemp -d)"
printf 'from-the-file\n' > "$secret_dir/v"
check "a set value wins" "$(MB_T=set MB_T_FILE="$secret_dir/v"; from_file MB_T; echo "$MB_T")" set
check "an empty one comes from the file" "$(MB_T='' MB_T_FILE="$secret_dir/v"; from_file MB_T; echo "$MB_T")" from-the-file
check "no file, nothing set" "$(unset MB_T; MB_T_FILE="$secret_dir/none"; from_file MB_T; echo "${MB_T-unset}")" unset
check "it prints nothing" "$(unset MB_T; MB_T_FILE="$secret_dir/v"; from_file MB_T 2>&1)" ''
rm -rf "$secret_dir"

# start_signer, with a stand-in signer: it writes down the keys it was
# given, then serves a socket at $MB_SIGNER_SOCKET (with python3; without
# it, start_signer's wait runs its full 10 seconds) until killed.
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/fake-signer" <<'FAKE'
#!/usr/bin/env bash
printf 'signer=%s\nanchor=%s\nkeystore=%s\nanchor_only=%s\n' \
  "${MB_SIGNER_KEY-unset}" "${MB_ANCHOR_KEY:-}" "${MB_ANCHOR_KEYSTORE:-}" "${MB_SIGNER_ANCHOR_ONLY:-}" > "$FAKE_OUT"
if command -v python3 > /dev/null; then
  exec python3 -c 'import socket,sys,time; s=socket.socket(socket.AF_UNIX); s.bind(sys.argv[1]); time.sleep(30)' "$MB_SIGNER_SOCKET"
fi
exec sleep 30
FAKE
chmod +x "$tmp/fake-signer"
export FAKE_OUT="$tmp/given" MB_SIGNER_BIN="$tmp/fake-signer" MB_SIGNER_SOCKET="$tmp/s.sock"
stop_fake() {
  kill "$SIGNER" 2>/dev/null || true
  wait "$SIGNER" 2>/dev/null || true
  rm -f "$MB_SIGNER_SOCKET" "$FAKE_OUT"
}
# (Made-up values, not keys.)
session_value='session-value-for-the-test'
anchor_value='anchor-value-for-the-test'

# Both keys: the signer gets both and its Keychain lookup is off; afterwards
# neither is in this shell or in anything it starts (the engine, the brain).
export MB_SIGNER_KEY="$session_value" MB_ANCHOR_KEY="$anchor_value"
start_signer
check "the signer started" "${SIGNER:+yes}" yes
check "the signer got the session key" "$(grep '^signer=' "$FAKE_OUT")" "signer=$session_value"
check "the signer got the anchor key" "$(grep '^anchor=' "$FAKE_OUT")" "anchor=$anchor_value"
check "the signer's keychain lookup is off" "$(grep '^keystore=' "$FAKE_OUT")" "keystore=none"
check "not anchor-only with a session key" "$(grep '^anchor_only=' "$FAKE_OUT")" "anchor_only="
check "no keys in this shell after" "${MB_SIGNER_KEY-unset}/${MB_ANCHOR_KEY-unset}" unset/unset
check "no keys in what starts after" \
  "$(bash -c 'echo "${MB_SIGNER_KEY-unset}/${MB_ANCHOR_KEY-unset}"')" unset/unset
stop_fake

# The session key alone: the signer starts without an anchor key.
export MB_SIGNER_KEY="$session_value"
start_signer
check "the signer started alone" "${SIGNER:+yes}" yes
check "no anchor key given" "$(grep '^anchor=' "$FAKE_OUT")" "anchor="
stop_fake

# The anchor key alone: the signer starts anchor-only (no session key at
# all, not even an empty one), says so in plain words, and the key is gone
# from this shell after.
export MB_ANCHOR_KEY="$anchor_value"
start_signer 2> "$tmp/warn"
check "the signer started anchor-only" "${SIGNER:+yes}" yes
check "anchor-only" "$(grep '^anchor_only=' "$FAKE_OUT")" "anchor_only=1"
check "no session key given" "$(grep '^signer=' "$FAKE_OUT")" "signer=unset"
check "it got the anchor key" "$(grep '^anchor=' "$FAKE_OUT")" "anchor=$anchor_value"
check "its keychain lookup is off" "$(grep '^keystore=' "$FAKE_OUT")" "keystore=none"
check "it says so" "$(grep -c 'starts anchor-only' "$tmp/warn")" 1
check "the anchor key removed" "${MB_ANCHOR_KEY-unset}" unset
check "no keys in what starts after it" \
  "$(bash -c 'echo "${MB_SIGNER_KEY-unset}/${MB_ANCHOR_KEY-unset}"')" unset/unset
stop_fake

# Neither key: no signer.
start_signer
check "no signer without a key" "${SIGNER:-none}" none
check "nothing started" "$([ -f "$FAKE_OUT" ] && echo started || echo no)" no

if [ "$fails" -ne 0 ]; then
  exit 1
fi
echo "container-start.sh: DATABASE_URL encoding, secrets from files and the signer's keys ok"
