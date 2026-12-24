#!/usr/bin/env bash
# Copies the Proof of Foresight specification (SPEC.md from the protocol's
# repository, metavert-io/proof-of-foresight) and its pump.fun profile
# (profiles/pumpfun.md, `pof-pumpfun/1`, since draft 2) into the web app, which
# shows them read-only at #/developers/pof/spec (the profile as its own page,
# after the specification's appendices). The copies are byte for byte; beside
# them, source.ts records the commit each came from and its SHA-256, and
# web/src/community/pof.test.ts fails if a copy no longer matches its hash
# (so the copies are never edited by hand: rerun this instead).
#
#   bash scripts/sync-pof-spec.sh [path to the proof-of-foresight checkout]
#
# Default path: ../proof-of-foresight beside this repository's checkout, else
# ~/github/metavert-io/proof-of-foresight. It refuses a source that is not a git
# checkout, a file git doesn't track, and a file with uncommitted changes, so
# the recorded commits are the text copied.
# Undo: git checkout -- web/src/community/developers/pof/spec/
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
# A worktree's .git is a file; the main checkout is two levels above a worktree.
main="$(git -C "$here" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"
main="${main%/.git}"
src="${1:-}"
if [[ -z "$src" ]]; then
  for c in "$main/../proof-of-foresight" "$here/../proof-of-foresight" "$HOME/github/metavert-io/proof-of-foresight"; do
    if [[ -f "$c/SPEC.md" ]]; then src="$c"; break; fi
  done
fi
if [[ -z "$src" || ! -f "$src/SPEC.md" ]]; then
  echo "sync-pof-spec: no proof-of-foresight checkout found; give its path" >&2
  exit 2
fi
if [[ "$(git -C "$src" rev-parse --is-inside-work-tree 2>/dev/null)" != "true" ]]; then
  echo "sync-pof-spec: $src is not a git checkout; the copies record the commit they came from, so give a checkout" >&2
  exit 2
fi
# The files copied: <path in the protocol's repository> <name in the web app> <constant in source.ts>.
files=(
  "SPEC.md SPEC.md SPEC_SOURCE"
  "profiles/pumpfun.md pumpfun.md PROFILE_SOURCE"
)
for f in "${files[@]}"; do
  read -r path _ _ <<<"$f"
  if [[ ! -f "$src/$path" ]]; then
    echo "sync-pof-spec: $src/$path is missing" >&2
    exit 2
  fi
  # git diff says nothing about a file git doesn't track, so ask first.
  if ! git -C "$src" ls-files --error-unmatch -- "$path" >/dev/null 2>&1; then
    echo "sync-pof-spec: $src/$path is not tracked by git; commit it first" >&2
    exit 1
  fi
  if ! git -C "$src" diff --quiet -- "$path" || ! git -C "$src" diff --cached --quiet -- "$path"; then
    echo "sync-pof-spec: $src/$path has uncommitted changes; commit them first" >&2
    exit 1
  fi
done

dest="$here/web/src/community/developers/pof/spec"
mkdir -p "$dest"
# source.ts is built with real newlines and written with printf '%s': its text is never a format, so a % or a
# backslash in it stays as it is.
nl=$'\n'
out="// Written by scripts/sync-pof-spec.sh: where the files beside it came from. Rerun the script; never edit by hand.$nl"
for f in "${files[@]}"; do
  read -r path name const <<<"$f"
  commit="$(git -C "$src" log -1 --format=%H -- "$path")"
  date="$(git -C "$src" log -1 --format=%cs -- "$path")"
  if [[ ! "$commit" =~ ^[0-9a-f]{40}$ || ! "$date" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then
    echo "sync-pof-spec: no commit found for $path in $src" >&2
    exit 1
  fi
  cp "$src/$path" "$dest/$name"
  sha="$(shasum -a 256 "$dest/$name" | cut -d' ' -f1)"
  out+="export const $const = {$nl  repo: 'metavert-io/proof-of-foresight',$nl  path: '$path',$nl  commit: '$commit',$nl  committed: '$date',$nl  sha256: '$sha',$nl}$nl"
  echo "sync-pof-spec: copied $path at ${commit:0:7} ($date), sha256 ${sha:0:12}…"
done
printf '%s' "$out" > "$dest/source.ts"
