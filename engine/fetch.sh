#!/bin/bash
set -euo pipefail
symbols=
[ "${1:-}" != symbols ] || symbols=1
only_commit=
[ "${1:-}" != commit ] || only_commit=1
cd "$(dirname "$0")"

fail() {
  echo "fetch: $*" >&2
  exit 1
}
none() {
  echo "fetch: $*" >&2
  exit 2
}

case $(uname -sm) in
"Darwin arm64")
  platform=mac asset=Chromium-mac-arm64.tar.xz app=Chromium.app
  publisher="tools/mac-engine-publish.sh on the Mac, after engine/build.sh"
  sha256sum() { shasum -a 256 "$@"; }
  ;;
"Linux x86_64" | MINGW*" x86_64")
  case $(uname -s) in
  Linux) platform=linux asset=Chromium-linux-x64.tar.xz ;;
  *) platform=windows asset=Chromium-windows-x64${symbols:+-symbols}.zip ;;
  esac
  [ -z "$symbols" ] || [ "$platform" = windows ] ||
    fail "only the Windows engine keeps its symbols apart; the Linux engine's are in its files."
  app=Chromium
  publisher="the engine-$platform workflow"
  ;;
*) fail "there's a prebuilt engine for Macs with Apple silicon, x86-64 Linux and x64 Windows only." ;;
esac

repo=$(git config -f prebuilt.ini prebuilt.repository)
built=
while read -r _ ref; do
  case $ref in *"^{}") continue ;; esac
  tagged=$(git rev-parse -q --verify "${ref#refs/tags/engine-"$platform"-}^{commit}" 2>/dev/null) ||
    continue
  git merge-base --is-ancestor "$tagged" HEAD 2>/dev/null || continue
  built+="$(git rev-list --count "$tagged..HEAD") $tagged"$'\n'
done < <(git ls-remote --tags "$repo.git" "refs/tags/engine-$platform-*")
[ -n "$built" ] ||
  none "no prebuilt $platform engine in $repo was built from this checkout's history. Fetch the history with git fetch --unshallow, or publish one with $publisher."
nearest=
commit=
while read -r _ tagged; do
  if [ -z "$nearest" ]; then
    nearest=$tagged commit=$tagged
  elif git merge-base --is-ancestor "$tagged" "$nearest"; then
    continue
  fi
  if ../tools/core-same.sh "$tagged" HEAD core engine/series engine/patches ':(exclude)*.md' 2>/dev/null; then
    commit=$tagged
    break
  fi
done < <(printf '%s' "$built" | sort -n)
if [ -n "$only_commit" ]; then
  echo "$commit"
  exit 0
fi
url=$repo/releases/download/engine-$platform-${commit:0:12}/$asset
sha256=$(curl -fsSL --retry 5 "$url.sha256") || none "the release engine-$platform-${commit:0:12} has no $asset yet."

git cat-file -e "$commit^{commit}" 2>/dev/null ||
  fail "the prebuilt engine's commit ${commit:0:12} isn't in this clone. Fetch the history with git fetch --unshallow."
status=0
../tools/core-same.sh --abi "$commit" - core/public/browser_core.h || status=$?
case $status in
0) ;;
1) none "core/public/browser_core.h has changed since the prebuilt engine (${commit:0:12}) other than by additions an older engine can take (tools/core-same.sh --abi). Build the engine with engine/build.sh." ;;
*) fail "couldn't compare core/public/browser_core.h with the prebuilt engine's (${commit:0:12})." ;;
esac

cache=${ILO_SETUP_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/ilo-setup}
[ -z "${GITHUB_ACTIONS:-}" ] || cache=
[ "$platform" != windows ] || cache=
prebuilt=$PWD/.deps/prebuilt
[ -z "$cache" ] || prebuilt=$cache/prebuilt
locked=
lock() {
  [ -n "$cache" ] && [ -z "$locked" ] || return 0
  mkdir -p "$cache"
  trap unlock EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM HUP
  local waited=0 holder
  until ln -s "$$" "$cache/lock" 2>/dev/null; do
    holder=$(readlink "$cache/lock" 2>/dev/null || true)
    if [ -n "$holder" ] && ! kill -0 "$holder" 2>/dev/null; then
      fail "process $holder, which has ended, holds $cache/lock. Remove it if no setup is running."
    fi
    [ "$waited" -gt 0 ] ||
      echo "fetch: waiting for the setup or fetch${holder:+ in process $holder} using $cache" >&2
    waited=$((waited + 1))
    [ "$waited" -lt 1800 ] || fail "$cache/lock was held for 30 minutes."
    sleep 1
  done
  locked=1
}
unlock() {
  if [ -n "$cache" ] && [ "$(readlink "$cache/lock" 2>/dev/null)" = "$$" ]; then
    rm -f "$cache/lock"
  fi
  locked=
}

dir=$prebuilt/$sha256
[ -d "$dir" ] || lock
if [ ! -d "$dir" ]; then
  mkdir -p "$prebuilt"
  name=${url##*/}
  archive=$dir.${name#*.}
  echo "fetch: downloading the prebuilt engine (${commit:0:12})" >&2
  curl -fL --retry 5 --progress-bar -o "$archive" "$url"
  echo "$sha256  $archive" | sha256sum -c --status ||
    { rm -f "$archive"; fail "the download doesn't match its sha256."; }
  rm -rf "$dir.part"
  mkdir "$dir.part"
  case $archive in
  *.zip) unzip -q "$archive" -d "$dir.part" ;;
  *) tar -xf "$archive" -C "$dir.part" ;;
  esac
  rm "$archive"
  echo "$commit" > "$dir.part/commit"
  mv "$dir.part" "$dir"
  [ -n "$symbols" ] || [ -n "$cache" ] ||
    find .deps/prebuilt -mindepth 1 -maxdepth 1 ! -name "$sha256" -exec rm -rf {} +
fi
if [ -n "$symbols" ] && [ "$platform" = mac ]; then
  [ -d "$dir/Chromium Framework.dSYM" ] || lock
  if ! [ -d "$dir/Chromium Framework.dSYM" ]; then
    url=${url%/*}/Chromium-mac-arm64-dSYMs.tar.xz
    sha256=$(curl -fsSL --retry 5 "$url.sha256") ||
      none "the release engine-mac-${commit:0:12} has no dSYMs, so its framework's frames can't be named."
    echo "fetch: downloading the prebuilt engine's dSYMs (${commit:0:12})" >&2
    archive=$dir.dSYMs.tar.xz
    curl -fL --retry 5 --progress-bar -o "$archive" "$url"
    echo "$sha256  $archive" | sha256sum -c --status ||
      { rm -f "$archive"; fail "the dSYMs' download doesn't match its sha256."; }
    rm -rf "$dir.dSYMs"
    mkdir "$dir.dSYMs"
    tar -xf "$archive" -C "$dir.dSYMs"
    rm "$archive"
    for each in "$dir.dSYMs"/*.dSYM; do
      [ "${each##*/}" = "Chromium Framework.dSYM" ] || [ -e "$dir/${each##*/}" ] || mv "$each" "$dir"
    done
    [ ! -d "$dir.dSYMs/Chromium Framework.dSYM" ] || mv "$dir.dSYMs/Chromium Framework.dSYM" "$dir"
    rm -rf "$dir.dSYMs"
  fi
  echo "$dir"
  exit 0
fi
echo "$dir/$app"
