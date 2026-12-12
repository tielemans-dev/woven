#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
repo=$(git config -f engine/prebuilt.ini prebuilt.repository)
tags=$(git ls-remote --tags "$repo.git" 'refs/tags/engine-mac-*' 'refs/tags/engine-windows-*')

engine() {
  local ref tagged built='' nearest='' found=''
  while read -r _ ref; do
    case $ref in refs/tags/engine-"$1"-*) ;; *) continue ;; esac
    case $ref in *"^{}") continue ;; esac
    tagged=$(git rev-parse -q --verify "${ref#refs/tags/engine-"$1"-}^{commit}" 2> /dev/null) ||
      continue
    git merge-base --is-ancestor "$tagged" "$2" || continue
    built+="$(git rev-list --count "$tagged..$2") $tagged"$'\n'
  done <<< "$tags"
  while read -r _ tagged; do
    [ -n "$tagged" ] || continue
    if [ -z "$nearest" ]; then
      nearest=$tagged found=$tagged
    elif git merge-base --is-ancestor "$tagged" "$nearest"; then
      continue
    fi
    if tools/core-same.sh "$tagged" "$2" core engine/series engine/patches ':(exclude)*.md' \
      2> /dev/null; then
      found=$tagged
      break
    fi
  done <<< "$(printf '%s' "$built" | sort -n)"
  [ -n "$found" ] && echo "$found"
}
# Release builds fetch by core key. A change to a build script alone can leave
# the published engine valid even when the history comparison stops earlier.
keyed() {
  local matches
  matches=$(tools/core-key.sh --built "$1" "$2" <<< "$tags") || exit 1
  [ -n "$matches" ]
}
fits() {
  local built
  keyed "$1" "$2" && return 0
  built=$(engine "$1" "$2") && tools/core-same.sh "$built" "$2" core engine ':(exclude)*.md'
}

head=$(git rev-parse HEAD)
while :; do
  if keyed mac "$head"; then
    commit=$head
    echo "A Mac engine has the core key of ${commit:0:12}." >&2
    break
  fi
  mac=$(engine mac "$head") ||
    { echo "No Mac engine in $repo was built from main's history." >&2; exit 1; }
  start=
  for each in $(git rev-list --first-parent --reverse "$mac..$head"); do
    if git merge-base --is-ancestor "$mac" "$each"; then
      start=$each
      break
    fi
  done
  changed=
  if [ -n "$start" ]; then
    for each in "$start" $(git rev-list --first-parent --reverse "$start..$head" -- core engine ':(exclude)*.md'); do
      tools/core-same.sh "$mac" "$each" core engine ':(exclude)*.md' 2> /dev/null ||
        keyed mac "$each" || { changed=$each; break; }
    done
  fi
  if [ -z "$changed" ]; then
    commit=$head
    newest=
    [ "$commit" = "$(git rev-parse HEAD)" ] && newest=", the newest commit"
    echo "The Mac engine (${mac:0:12}) has the core of ${commit:0:12}$newest." >&2
    break
  fi
  commit=$(git rev-parse "$changed^")
  if git merge-base --is-ancestor "$mac" "$commit"; then
    echo "The Mac engine (${mac:0:12}) is from before ${changed:0:12}, which changed core/ or" \
      "engine/, so the nightly is ${commit:0:12}, the commit before it." >&2
    break
  fi
  echo "The Mac engine (${mac:0:12}) was built on a branch that ${changed:0:12} merged with" \
    "another core, so no commit of main's has its core; trying the one taken at ${commit:0:12}." >&2
  head=$commit
done
fits mac "$commit" || {
  echo "The Mac engine engine/fetch.sh takes at ${commit:0:12} has another core." >&2
  exit 1
}
windows=true
fits windows "$commit" || windows=false
while parent=$(git rev-parse -q --verify "$commit^") &&
  git diff --quiet "$parent" "$commit" -- . ':(exclude)mobile' &&
  fits mac "$parent" && { [ "$windows" = false ] || fits windows "$parent"; }; do
  echo "${commit:0:12} changed only mobile/, the iPhone app's, so the nightly is ${parent:0:12}," \
    "the commit before it." >&2
  commit=$parent
done
if [ "$windows" = false ]; then
  echo "No Windows engine has the core of ${commit:0:12}, so the feed keeps Windows' previous" \
    "build." >&2
fi
echo "commit=$commit"
echo "windows=$windows"
