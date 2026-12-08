#!/bin/bash
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=check GIT_AUTHOR_EMAIL=check@example.test
export GIT_COMMITTER_NAME=check GIT_COMMITTER_EMAIL=check@example.test
export ILO_SETUP_CACHE=$scratch/cache
unset ENGINE_FETCH_STRICT GITHUB_ACTIONS
failed=0

case $(uname -sm) in
"Darwin arm64") os=mac asset=Chromium-mac-arm64.tar.xz app=Chromium.app ;;
"Linux x86_64") os=linux asset=Chromium-linux-x64.tar.xz app=Chromium ;;
*) os= ;;
esac

fail() {
  echo "engine-fetch-test: $*"
  failed=1
}

history() {
  local dir
  dir=$(mktemp -d "$scratch/history.XXXX")
  git init -q --bare "$dir-engines.git"
  cd "$dir" || exit 1
  git init -q -b main
  mkdir -p tools core engine/patches
  cp "$here/tools/core-same.sh" "$here/tools/core-key.sh" tools/
  cp "$here/engine/fetch.sh" engine/
  printf '[prebuilt]\n\trepository = file://%s\n' "$dir-engines" > engine/prebuilt.ini
  printf '[chromium]\n\tversion = 150.0.1.2\n[ungoogled-chromium]\n\ttag = 150.0.1.2-1\n' > engine/pins.ini
  echo 'int a = 1;' > core/a.cc
  echo 'int b = 1;' > core/b.cc
  echo 'one.patch' > engine/series
}

commit() {
  [ $# -lt 3 ] || echo "$3" > "$2"
  git add -A
  git commit -q -m "$1"
  eval "$1=$(git rev-parse HEAD)"
}

# A release as the engine workflows publish it before core keys: engine-<os>-<commit>.
engine() {
  local each
  for each in mac linux windows; do
    git push -q "$PWD-engines.git" "$1:refs/tags/engine-$each-$(git rev-parse --short=12 "$1")"
  done
}

# The release and its key tag, as tools/engine-key-publish.sh adds it.
keyed() {
  local each
  engine "$1"
  for each in mac linux windows; do
    git push -q "$PWD-engines.git" "$1:refs/tags/$(tools/core-key.sh --tag "$each" "$1")"
  done
}

# The release's asset, which fetch.sh downloads over file://.
asset() {
  local release
  release=$PWD-engines/releases/download/engine-$os-$(git rev-parse --short=12 "$1")
  mkdir -p "$release" "$scratch/asset/$app"
  echo "$1" > "$scratch/asset/$app/built"
  tar -cJf "$release/$asset" -C "$scratch/asset" "$app"
  rm -rf "$scratch/asset"
  (cd "$release" && if command -v sha256sum > /dev/null; then sha256sum "$asset"; else shasum -a 256 "$asset"; fi) |
    cut -d' ' -f1 > "$release/$asset.sha256"
}

# Forgets a commit, as a clone without a deleted scratch branch has.
forget() {
  git branch -q -D "$1"
  git reflog expire --expire=now --all
  git gc -q --prune=now
  ! git cat-file -e "$2^{commit}" 2> /dev/null || fail "setup: ${2:0:12} is still in the clone."
}

expect() {
  local got
  got=$(engine/fetch.sh commit 2> "$scratch/why") || {
    fail "$2: it failed: $(cat "$scratch/why")"
    return
  }
  [ "$got" = "$1" ] || fail "$2: it took the engine of ${got:0:12}, not ${1:0:12}."
}

key() {
  tools/core-key.sh "$@" 2> /dev/null
}

same_key() {
  [ "$(key "$1")" = "$(key "$2")" ] || fail "core key: $3 changed the key."
}

other_key() {
  [ "$(key "$1")" != "$(key "$2")" ] || fail "core key: $3 kept the key."
}

# The key: a hash of the core's inputs alone.
history
commit c0
mkdir -p core/docs
commit md core/docs/notes.md 'notes'
commit md2 engine/patches/README.md 'patches'
commit outside app.txt app
same_key "$c0" "$md2" "a *.md in core/ or engine/patches"
same_key "$c0" "$outside" "a file outside the core"
commit ug engine/pins.ini "$(sed 's/150.0.1.2-1/150.0.1.2-2/' engine/pins.ini)"
same_key "$c0" "$ug" "a pins.ini change other than Chromium's version"
commit core core/a.cc 'int a = 2;'
other_key "$ug" "$core" "a change to core/"
commit patch engine/patches/one.patch 'diff'
other_key "$core" "$patch" "a new file in engine/patches/"
commit series engine/series 'two.patch'
other_key "$patch" "$series" "a change to engine/series"
commit pin engine/pins.ini "$(sed 's/version = 150.0.1.2/version = 150.0.1.3/' engine/pins.ini)"
other_key "$series" "$pin" "a change to Chromium's version"
git checkout -q --orphan rebuilt "$c0"
git commit -q -m rebuilt
same_key "$c0" HEAD "another history with the same files"
[ "$(key "$c0")" = "$(key "$c0")" ] && [ "$(key "$c0" | tr -d '\n' | wc -c | tr -d ' ')" = 16 ] ||
  fail "core key: it isn't 16 hex digits, the same each time: $(key "$c0")."
[ "$(tools/core-key.sh --tag mac "$c0")" = "engine-mac-key-$(key "$c0")-$c0" ] ||
  fail "core key: --tag names $(tools/core-key.sh --tag mac "$c0")."

# Engines by ancestry, where no engine has HEAD's key.
history
commit c0
engine "$c0"
commit c1 core/a.cc 'int a = 2;'
engine "$c1"
expect "$c1" "an engine built at the commit"

history
commit c0
engine "$c0"
commit c1 engine/series 'two.patch'
engine "$c1"
commit c2 app.txt app
expect "$c1" "an engine a commit behind, on the same core"

history
commit c0
engine "$c0"
git checkout -q -b batch
commit b1 core/b.cc 'int b = 2;'
engine "$b1"
git checkout -q main
commit m1 app.txt main
commit m2 app2.txt main
commit m3 app3.txt main
engine "$m3"
git merge -q --no-ff -m landing batch
expect "$b1" "a landing's merge, where main's own engine is nearer but lacks the batch's core"

history
commit c0
engine "$c0"
commit c1 app.txt app
engine "$c1"
commit c2 core/a.cc 'int a = 2;'
expect "$c1" "a branch whose core no engine has, which takes the nearest"

history
commit c0
engine "$c0"
commit c1 core/a.cc 'int a = 2;'
engine "$c1"
commit c2 core/a.cc 'int a = 1;'
expect "$c1" "an engine the nearest was built over, which isn't compared"

history
commit c0
keyed "$c0"
commit c1 app.txt app
engine "$c1"
commit c2 core/a.cc 'int a = 2;'
expect "$c1" "key tags of another core, which leave it to ancestry"

# Engines by key.
history
commit c0
engine "$c0"
git checkout -q -b batch
commit b1 core/b.cc 'int b = 2;'
keyed "$b1"
git checkout -q main
commit m1 app.txt main
commit m2 core/b.cc 'int b = 2;'
expect "$b1" "a rebased landing, which isn't the batch's descendant but has its core"
ENGINE_FETCH_STRICT=1 expect "$b1" "a rebased landing in a release"

history
commit c0
engine "$c0"
git checkout -q -b batch
commit b1 core/a.cc 'int a = 2;'
keyed "$b1"
git checkout -q main
commit m1 core/a.cc 'int a = 2;'
keyed "$m1"
git checkout -q -b later
commit l1 app.txt app
forget batch "$b1"
expect "$m1" "two engines with the key, of which it takes the one in the clone"

history
commit c0
engine "$c0"
git checkout -q -b batch
commit b1 core/a.cc 'int a = 2;'
keyed "$b1"
git checkout -q main
commit m1 core/a.cc 'int a = 2;'
forget batch "$b1"
expect "$b1" "an engine with the key built from a commit the clone doesn't have"

# Releases take no engine but one with HEAD's key.
history
commit c0
engine "$c0"
commit c1 app.txt app
status=0
ENGINE_FETCH_STRICT=1 engine/fetch.sh commit > /dev/null 2> "$scratch/why" || status=$?
[ "$status" = 1 ] || fail "a release with only an ancestor's engine: exit $status, not 1."
grep -q "core key" "$scratch/why" || fail "a release with only an ancestor's engine: it didn't name the key: $(cat "$scratch/why")"
expect "$c0" "the same commit outside a release, which takes the ancestor's"

# The download, and the commit it records for tools/engine-changes.sh.
if [ -n "$os" ]; then
  fetched() {
    local got
    got=$(engine/fetch.sh 2> "$scratch/why") || {
      fail "$3: the download failed: $(cat "$scratch/why")"
      return
    }
    [ "$(cat "$got/built" 2> /dev/null)" = "$1" ] || fail "$3: it downloaded $got, not ${1:0:12}'s engine."
    [ "$(cat "${got%/*}/commit" 2> /dev/null)" = "$2" ] ||
      fail "$3: it recorded $(cat "${got%/*}/commit" 2> /dev/null), not ${2:0:12}."
  }
  history
  commit c0
  engine "$c0"
  git checkout -q -b batch
  commit b1 core/a.cc 'int a = 2;'
  keyed "$b1"
  asset "$b1"
  git checkout -q main
  commit m1 core/a.cc 'int a = 2;'
  fetched "$b1" "$b1" "an engine with the key in the clone"
  rm -rf "$ILO_SETUP_CACHE"
  forget batch "$b1"
  fetched "$b1" "$m1" "an engine with the key from another history, which records HEAD"
  rm -rf "$ILO_SETUP_CACHE"
else
  echo "engine-fetch-test: skipped the download, as there's no prebuilt engine for $(uname -sm)."
fi

[ "$failed" = 0 ] &&
  echo "engine-fetch-test: fetch.sh takes the engine with HEAD's core key, else the one with the core by history, else the nearest."
exit "$failed"
