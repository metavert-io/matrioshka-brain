#!/usr/bin/env bash
# Publish check: run before every push. Exits non-zero on any finding.
# Scans every file git would publish (tracked + untracked, not ignored) for
# credentials and for the terms in the local deny-list (.public-deny, one
# regex per line; kept out of the repo).
set -u
cd "$(dirname "$0")/.."
files=$(git ls-files --cached --others --exclude-standard)
n=0
report() { echo "FINDING: $1"; n=$((n + 1)); }

# Credentials: key-shaped strings and connection strings with passwords.
# Only file and line are printed, never the matching text: this check runs in
# terminals and agent transcripts, and a real key must not land there.
while IFS= read -r hit; do report "credential-like: $hit (contents withheld)"; done < <(
  printf '%s\n' $files | grep -v -E '\.(png|jpg|jpeg|webp|mp4|woff2?|ico)$|package-lock\.json|Cargo\.lock' |
  xargs grep -n -I -E '(mongodb(\+srv)?|postgres(ql)?)://[^:/@ ]+:[^@ $]+@|api-key=[0-9a-f-]{30,}|CG-[A-Za-z0-9]{20,}|x-cg-pro-api-key: *[A-Za-z0-9-]{12,}|-----BEGIN [A-Z ]*PRIVATE KEY-----|ghp_[A-Za-z0-9]{30,}|sk-[A-Za-z0-9]{30,}' 2>/dev/null |
  grep -v 'scripts/check-public.sh' | cut -d: -f1,2)

# Local deny-list (private names, paths, hosts).
if [ -f .public-deny ]; then
  while IFS= read -r term; do
    [ -z "$term" ] && continue
    case "$term" in \#*) continue ;; esac
    while IFS= read -r hit; do report "deny-list: $hit"; done < <(
      printf '%s\n' $files | xargs grep -n -I -i -E "$term" 2>/dev/null | grep -v 'scripts/check-public.sh' | cut -c1-160)
  done < .public-deny
else
  report "no .public-deny file: create one before publishing"
fi

# Files that must never be published.
for f in $files; do
  case "$f" in
    .env|.env.*) [ "$f" = ".env.example" ] || report "env file: $f" ;;
    fly.toml|deploy.env|CLAUDE.local.md) report "local deploy file: $f" ;;
  esac
done

echo "$n finding(s)"
[ "$n" -eq 0 ]
