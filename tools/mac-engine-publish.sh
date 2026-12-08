#!/bin/bash
set -euo pipefail
symbols=
[ "${1:-}" != symbols ] || symbols=1
local_dsyms=
root=$(cd "$(dirname "$0")/.." && pwd)
engine=$root/engine
out=$engine/.deps/src/out/${BUILD_OUT:-Release}

fail() {
  echo "mac-engine-publish: $*" >&2
  exit 1
}

[ "$(uname -sm)" = "Darwin arm64" ] || fail "the Mac's engine is built on a Mac with Apple silicon."
[ -z "$(git -C "$root" status --porcelain -- engine core)" ] ||
  fail "engine/ or core/ has uncommitted changes. Commit them first."
commit=$(git -C "$root" rev-parse HEAD)
repo=$(git -C "$root" config -f engine/prebuilt.ini prebuilt.repository)
repo=${repo#https://github.com/}
source=$(cat "$root/app/branding/repository")
gh api "repos/${source#https://github.com/}/commits/$commit" --silent 2>/dev/null ||
  fail "$source has no commit ${commit:0:12}. Push it first."
version=$(git -C "$root" config -f engine/pins.ini chromium.version)
built=$(sed -n 's/^[A-Z]*=//p' "$engine/.deps/src/chrome/VERSION" | paste -sd. -)
[ "$built" = "$version" ] ||
  fail "the tree has Chromium $built and pins.ini names $version. Update it with engine/setup.sh update."
tag=engine-mac-${commit:0:12}
framework="Chromium.app/Contents/Frameworks/Chromium Framework.framework/Chromium Framework"
published() {
  local there
  there=$(gh api "repos/$repo/releases/tags/$tag" --jq '.assets[] | select(.name == "'"${1:-Chromium-mac-arm64.tar.xz}"'") |
    "\(if (.label // "") == "" then .name else .label end) uploaded \(.created_at)"' 2>/dev/null) || there=
  echo "$there"
}
there=$(published)

if [ -n "$symbols" ]; then
  [ -n "$local_dsyms" ] ||
    fail "a dSYM built here holds this Mac's build directory, and $repo is public: publishing one waits on the owner's yes (#2951)."
  [ -n "$there" ] || fail "$tag has no engine to add dSYMs to."
  there=$(published Chromium-mac-arm64-dSYMs.tar.xz)
  [ -z "$there" ] || { echo "mac-engine-publish: $tag already has its dSYMs, $there."; exit 0; }
  mkdir -p "$engine/.deps/publish"
  shipped=$(mktemp -d "$engine/.deps/publish/shipped.XXXX")
  curl -fsSL --retry 5 "https://github.com/$repo/releases/download/$tag/Chromium-mac-arm64.tar.xz" |
    tar -xJf - -C "$shipped" "Chromium.app/Contents/Frameworks/Chromium Framework.framework/Versions/*/Chromium Framework" ||
    { rm -rf "$shipped"; fail "couldn't take the framework out of $tag's engine."; }
  status=0
  "$root/tools/mac-dsyms.sh" "$out" "$(echo "$shipped"/Chromium.app/Contents/Frameworks/*/Versions/*/Chromium\ Framework)" \
    "$engine/.deps/publish" "$local_dsyms" || status=$?
  rm -rf "$shipped"
  [ "$status" = 0 ] || fail "the dSYMs in $out aren't the build $tag published, so none are uploaded."
  archive=$engine/.deps/publish/Chromium-mac-arm64-dSYMs.tar.xz
  gh release upload "$tag" -R "$repo" "$archive#Chromium-mac-arm64-dSYMs.tar.xz, from tools/mac-engine-publish.sh symbols" "$archive.sha256"
  rm "$archive" "$archive.sha256"
  echo "mac-engine-publish: added the dSYMs to $tag."
  exit 0
fi
packed=$(published core-syntax.tar.zst)
if [ -n "$there" ] && [ -n "$packed" ]; then
  echo "mac-engine-publish: $tag already has its engine, $there, and its core's headers, $packed."
  "$root/tools/engine-key-publish.sh" mac
  exit 0
fi
"$engine/build.sh"

mkdir -p "$engine/.deps/publish"
archive=$engine/.deps/publish/Chromium-mac-arm64.tar.xz
dsyms=$engine/.deps/publish/Chromium-mac-arm64-dSYMs.tar.xz
pack=$engine/.deps/publish/core-syntax.tar.zst
if [ -z "$there" ]; then
  tar -cJf "$archive" --no-mac-metadata --options xz:threads=0 -C "$out" Chromium.app
  shasum -a 256 "$archive" | cut -d' ' -f1 >"$archive.sha256"
  [ -z "$local_dsyms" ] ||
    "$root/tools/mac-dsyms.sh" "$out" "$out/$framework" "$engine/.deps/publish" "$local_dsyms"
fi
if [ -z "$packed" ]; then
  python3 -I "$engine/core_syntax.py" pack "$engine/.deps/src" "$pack" "out/${BUILD_OUT:-Release}"
  shasum -a 256 "$pack" | cut -d' ' -f1 >"$pack.sha256"
fi
gh release view "$tag" -R "$repo" >/dev/null 2>&1 ||
  gh release create "$tag" -R "$repo" --target main --title "Mac engine ${commit:0:12}" --latest=false \
    --notes "The Mac engine (Chromium $version, Apple silicon) built from $source/commit/$commit, which holds its source."
set --
if [ -z "$there" ]; then
  there=$(published)
  if [ -n "$there" ]; then
    echo "mac-engine-publish: $tag already has its engine, $there, so this build's engine isn't uploaded."
  else
    set -- "$archive#Chromium-mac-arm64.tar.xz, from tools/mac-engine-publish.sh" "$archive.sha256"
    [ -z "$local_dsyms" ] ||
      set -- "$@" "$dsyms#Chromium-mac-arm64-dSYMs.tar.xz, from tools/mac-engine-publish.sh" "$dsyms.sha256"
  fi
fi
if [ -z "$packed" ]; then
  packed=$(published core-syntax.tar.zst)
  if [ -n "$packed" ]; then
    echo "mac-engine-publish: $tag already has its core's headers, $packed, so this build's aren't uploaded."
  else
    set -- "$@" "$pack#core-syntax.tar.zst, from tools/mac-engine-publish.sh" "$pack.sha256"
  fi
fi
[ $# = 0 ] || gh release upload "$tag" -R "$repo" "$@"
"$root/tools/engine-key-publish.sh" mac
rm -f "$archive" "$archive.sha256" "$dsyms" "$dsyms.sha256" "$pack" "$pack.sha256"
[ $# = 0 ] || echo "mac-engine-publish: released $tag."
