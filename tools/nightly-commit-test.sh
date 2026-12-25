#!/bin/bash
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=check GIT_AUTHOR_EMAIL=check@example.test
export GIT_COMMITTER_NAME=check GIT_COMMITTER_EMAIL=check@example.test
failed=0

history() {
  local dir
  dir=$(mktemp -d "$scratch/history.XXXX")
  git init -q --bare "$dir-engines.git"
  cd "$dir" || exit 1
  git init -q -b main
  mkdir -p tools core engine
  cp "$here/tools/nightly-commit.sh" "$here/tools/core-same.sh" "$here/tools/core-key.sh" tools/
  git config -f engine/pins.ini chromium.version 158.0.0.0
  printf '[prebuilt]\n\trepository = %s\n' "$dir-engines" > engine/prebuilt.ini
  echo 'int a = 1;' > core/a.cc
  echo 'int b = 1;' > core/b.cc
}

commit() {
  [ $# -lt 3 ] || echo "$3" > "$2"
  git add -A
  git commit -q -m "$1"
  eval "$1=$(git rev-parse HEAD)"
}

engine() {
  git push -q "$PWD-engines.git" "$2:refs/tags/engine-$1-$(git rev-parse --short=12 "$2")"
}

expect() {
  local out got
  out=$(tools/nightly-commit.sh 2> "$scratch/why") || {
    echo "nightly-commit-test: $3: it failed: $(cat "$scratch/why")"
    failed=1
    return
  }
  got=$(printf '%s\n' "$out" | sed -n 's/^commit=//p')/$(printf '%s\n' "$out" | sed -n 's/^windows=//p')
  if [ "$got" != "$1/$2" ]; then
    echo "nightly-commit-test: $3: it named ${got%/*} with windows=${got#*/}, not $1 with windows=$2:" \
      "$(cat "$scratch/why")"
    failed=1
  fi
}

history
commit c0
engine mac "$c0"
engine windows "$c0"
commit c1 app.txt app
expect "$c1" true "an engine on main's line, its core unchanged since"

history
commit c0
engine mac "$c0"
for os in mac windows; do
  git push -q "$PWD-engines.git" "$c0:refs/tags/$(tools/core-key.sh --tag "$os" "$c0")"
done
commit c1 engine/build.sh 'echo build'
commit c2 app.txt 'enable the nightly feed'
expect "$c2" true "the published engines match despite a build script change"
commit c3 core/a.cc 'int a = 2;'
commit c4 app.txt 'newer app'
expect "$c2" true "a new core falls back to the last commit with the published key"

history
commit c0
engine mac "$c0"
engine windows "$c0"
commit c1 engine/README.md docs
commit c2 app.txt app
expect "$c2" true "a docs edit in engine/ after the engine"

history
commit c0
engine mac "$c0"
commit c1 app.txt app
commit c2 core/a.cc 'int a = 2;'
commit c3 app.txt app2
expect "$c1" false "a core change after the engine, which no Windows engine has"

history
commit c0
engine mac "$c0"
git checkout -q -b batch
commit b1 core/b.cc 'int b = 2;'
engine mac "$b1"
git checkout -q main
commit c1 app.txt app
git merge -q --no-ff -m merge batch
commit c3 app.txt app2
expect "$c3" false "a batch's engine, whose merge keeps its core"

history
commit c0
engine mac "$c0"
commit c1 core/a.cc 'int a = 2;'
git checkout -q -b batch
commit b1 core/b.cc 'int b = 2;'
engine mac "$b1"
git checkout -q main
commit c2 core/a.cc 'int a = 3;'
git merge -q --no-ff -m merge batch
commit c3 app.txt app
expect "$c0" false "a batch's engine whose branch had merged a newer core of main's"

history
commit c0
engine mac "$c0"
git checkout -q -b batch
commit b1 core/b.cc 'int b = 2;'
engine mac "$b1"
git checkout -q main
commit m1 app.txt main
commit m2 app2.txt main
commit m3 app3.txt main
engine mac "$m3"
git merge -q --no-ff -m landing batch
commit c4 app.txt app
expect "$c4" false "a landing after main built a nearer engine without the batch's core"

history
commit c0
engine mac "$c0"
engine windows "$c0"
commit c1 app.txt app
mkdir mobile
commit p1 mobile/a.swift 'let a = 1'
commit p2 mobile/a.swift 'let a = 2'
expect "$c1" true "phone-only commits at main's head"

history
commit c0
engine mac "$c0"
mkdir mobile
commit p1 mobile/a.swift 'let a = 1'
commit c1 app.txt app
expect "$c1" false "a desktop commit after a phone-only one"

history
commit c0
engine mac "$c0"
mkdir mobile
echo 'let a = 1' > mobile/a.swift
commit c1 app.txt app
expect "$c1" false "a commit that changed mobile/ and the desktop's files"

history
commit c0
engine mac "$c0"
git checkout -q -b phone
mkdir mobile
commit p1 mobile/a.swift 'let a = 1'
git checkout -q main
commit c1 app.txt app
git merge -q --no-ff -m merge phone
expect "$c1" false "a merge that brought only mobile/"

history
commit c0
engine mac "$c0"
commit c1 core/a.cc 'int a = 2;'
mkdir mobile
commit p1 mobile/a.swift 'let a = 1'
engine mac "$p1"
engine windows "$p1"
expect "$p1" true "an engine built from a phone-only commit"
commit p2 mobile/a.swift 'let a = 2'
expect "$p1" true "a phone-only commit after the one the engines were built from"

history
commit c0
engine mac "$c0"
mkdir mobile
commit p1 mobile/a.swift 'let a = 1'
engine windows "$p1"
expect "$p1" true "a Windows engine built from a phone-only commit"

[ "$failed" = 0 ] || exit 1
echo "ok: nightly-commit.sh names the newest commit of main's that a Mac engine fits."
