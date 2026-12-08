#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

case $(uname -s) in
Darwin) link=app/.deps/Chromium.app ;;
*) link=app/.deps/engine ;;
esac
engine=$(cd "$link" 2> /dev/null && pwd -P) || engine=
out=${engine%/*}
case $engine in
*/prebuilt/*) out= ;;
esac
if [ -n "$engine" ] && [ -n "$out" ] && [ -f "$out/browser_core.h.built" ]; then
  tree=$out/../..
  built=$out/browser_core.h.built
  echo "$out"
  find core -type f | while read -r file; do
    there=$tree/browser_core/${file#core/}
    { cmp -s "$file" "$there" && [ ! "$there" -nt "$built" ]; } || echo "$file"
  done
  find engine/patches -type f | while read -r file; do
    there=$tree/.browser_core-series/${file#engine/patches/}
    { cmp -s "$file" "$there" && [ ! "$there" -nt "$built" ]; } || echo "$file"
  done
else
  # A prebuilt engine's folder records the commit it was built from, written
  # at download. Windows copies the engine and names its source in .from.
  source=$engine
  [ -z "$engine" ] || [ ! -f "$engine/.from" ] || source=$(cat "$engine/.from")
  commit=
  case $source in
  */prebuilt/*)
    [ ! -f "${source%/*}/commit" ] || commit=$(tr -d '[:space:]' < "${source%/*}/commit")
    ;;
  esac
  if [ -z "$commit" ]; then
    [ -z "$source" ] || echo "engine-changes: the linked engine has no commit record (downloaded before fetch.sh wrote one), so asking fetch.sh commit, which needs the network." >&2
    commit=$(engine/fetch.sh commit)
  fi
  echo "$commit"
  git diff --name-only "$commit" -- core engine/patches
fi
