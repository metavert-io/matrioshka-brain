#!/usr/bin/env bash
# Tests scripts/sync-pof-spec.sh against throwaway checkouts in a temporary
# directory (nothing outside it is touched): it refuses a source that isn't a
# git checkout, a file git doesn't track and a file with uncommitted changes,
# writing nothing in each case; and from a clean checkout it copies both files
# byte for byte and records each one's commit, date and SHA-256 in source.ts.
#
#   bash scripts/test_sync_pof_spec.sh
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/sync-pof-spec.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fail() {
  echo "test_sync_pof_spec: FAIL: $*" >&2
  exit 1
}
g() { git -C "$1" -c user.email=test@example.invalid -c user.name=test "${@:2}" >/dev/null; }

# A copy of the script in a tree of its own, so it writes only there.
site="$tmp/site"
mkdir -p "$site/scripts" "$site/web/src/community/developers/pof/spec"
cp "$script" "$site/scripts/"
spec="$site/web/src/community/developers/pof/spec"
run() { bash "$site/scripts/sync-pof-spec.sh" "$1" 2>"$tmp/err"; }

# The protocol's two files, in a directory that is not yet a git checkout.
src="$tmp/pof"
mkdir -p "$src/profiles"
printf '# Spec\n\nDraft text.\n' >"$src/SPEC.md"
printf '# Profile\n' >"$src/profiles/pumpfun.md"

# 1. Not a git checkout.
if run "$src"; then fail "accepted a directory that isn't a git checkout"; fi
grep -q "not a git checkout" "$tmp/err" || fail "unclear error for a non-git source: $(cat "$tmp/err")"
[[ -z "$(ls -A "$spec")" ]] || fail "wrote files for a non-git source"

# 2. A file git doesn't track.
g "$src" init -q
g "$src" add SPEC.md
g "$src" commit -q -m spec
if run "$src"; then fail "accepted an untracked profile"; fi
grep -q "profiles/pumpfun.md is not tracked" "$tmp/err" || fail "unclear error for an untracked file: $(cat "$tmp/err")"
[[ -z "$(ls -A "$spec")" ]] || fail "wrote files for an untracked profile"

# 3. Uncommitted changes.
g "$src" add profiles/pumpfun.md
g "$src" commit -q -m profile
printf 'edited\n' >>"$src/SPEC.md"
if run "$src"; then fail "accepted uncommitted changes"; fi
grep -q "SPEC.md has uncommitted changes" "$tmp/err" || fail "unclear error for uncommitted changes: $(cat "$tmp/err")"
[[ -z "$(ls -A "$spec")" ]] || fail "wrote files for uncommitted changes"
g "$src" checkout -q -- SPEC.md

# 4. A clean checkout: both files byte for byte, and their commits, dates and hashes.
run "$src" >/dev/null || fail "refused a clean checkout: $(cat "$tmp/err")"
cmp -s "$src/SPEC.md" "$spec/SPEC.md" || fail "SPEC.md not copied byte for byte"
cmp -s "$src/profiles/pumpfun.md" "$spec/pumpfun.md" || fail "the profile not copied byte for byte"
head="$(git -C "$src" rev-parse HEAD)"
spec_commit="$(git -C "$src" log -1 --format=%H -- SPEC.md)"
for want in \
  "export const SPEC_SOURCE = {" \
  "  commit: '$spec_commit'," \
  "export const PROFILE_SOURCE = {" \
  "  path: 'profiles/pumpfun.md'," \
  "  commit: '$head'," \
  "  sha256: '$(shasum -a 256 "$src/SPEC.md" | cut -d' ' -f1)'," \
  "  sha256: '$(shasum -a 256 "$src/profiles/pumpfun.md" | cut -d' ' -f1)',"; do
  grep -qxF "$want" "$spec/source.ts" || fail "source.ts lacks: $want"
done
grep -Eq "^  committed: '[0-9]{4}-[0-9]{2}-[0-9]{2}',$" "$spec/source.ts" || fail "source.ts has no commit date"
[[ "$(grep -c '^}$' "$spec/source.ts")" == 2 ]] || fail "source.ts is malformed"

echo "test_sync_pof_spec: ok"
