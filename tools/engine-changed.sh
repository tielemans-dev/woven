#!/bin/bash
build() {
  echo "engine-changed: $*"
  exit 0
}
same() {
  echo "engine-changed: $*"
  exit 3
}

case ${1:-} in
linux) own=engine/linux asset=Chromium-linux-x64.tar.xz ;;
windows) own=engine/windows/cross asset=Chromium-windows-x64.zip ;;
*) build "usage: engine-changed.sh linux|windows; building, as it can't tell." ;;
esac
platform=$1
inputs=(core engine/pins.ini engine/series engine/patches engine/tree.sh "$own" engine/icons.py
  app/platform/windows/package/Assets/woven.ico ':(exclude)*.md')

cd "$(dirname "$0")/.." || build "no checkout to read."
repo=$(git config -f engine/prebuilt.ini prebuilt.repository) || build "no engine/prebuilt.ini."
tags=$(git ls-remote --tags "$repo.git" "refs/tags/engine-$platform-*") ||
  build "couldn't list $repo's engine-$platform releases."
# An engine published under HEAD's core key (tools/core-key.sh) has its core
# whatever its history; its other inputs are compared below.
commit=
for each in $(printf '%s\n' "$tags" | tools/core-key.sh --built "$platform" HEAD 2>/dev/null); do
  git cat-file -e "$each^{commit}" 2>/dev/null || continue
  commit=$each
  break
done
if [ -z "$commit" ]; then
  built=
  while read -r _ ref; do
    case $ref in "" | *"^{}") continue ;; esac
    tagged=$(git rev-parse -q --verify "${ref#refs/tags/engine-"$platform"-}^{commit}" 2>/dev/null) ||
      continue
    git merge-base --is-ancestor "$tagged" HEAD 2>/dev/null || continue
    built+="$(git rev-list --count "$tagged..HEAD") $tagged"$'\n'
  done <<<"$tags"
  nearest=
  while read -r _ tagged; do
    [ -n "$tagged" ] || continue
    if [ -z "$nearest" ]; then
      nearest=$tagged commit=$tagged
    elif git merge-base --is-ancestor "$tagged" "$nearest"; then
      continue
    fi
    if tools/core-same.sh "$tagged" HEAD core engine/series engine/patches ':(exclude)*.md' 2>/dev/null; then
      commit=$tagged
      break
    fi
  done <<<"$(printf '%s' "$built" | sort -n)"
fi
head=$(git rev-parse --short=12 HEAD)
[ -n "$commit" ] || build "no engine-$platform release was built from $head's history."
tag=engine-$platform-${commit:0:12}
curl -fsSIL -o /dev/null "$repo/releases/download/$tag/$asset.sha256" ||
  build "$tag has no $asset."
tools/core-same.sh "$commit" HEAD "${inputs[@]}"
case $? in
0) same "$head has the core and engine of $tag, to the compiler." ;;
1) build "$head's core or engine differs from $tag's." ;;
*) build "couldn't compare $head with $tag." ;;
esac
