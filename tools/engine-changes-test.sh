#!/bin/bash
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=check GIT_AUTHOR_EMAIL=check@example.test
export GIT_COMMITTER_NAME=check GIT_COMMITTER_EMAIL=check@example.test
failed=0

case $(uname -s) in
Darwin) link=Chromium.app ;;
*) link=engine ;;
esac

# A checkout with two commits, a fetch.sh that records its calls and fails as
# the network would, and a prebuilt engine folder at the first commit.
repo=$scratch/repo
mkdir -p "$repo/tools" "$repo/engine/patches" "$repo/core" "$repo/app/.deps"
cd "$repo" || exit 1
git init -q -b main
cp "$here/tools/engine-changes.sh" tools/
cat > engine/fetch.sh <<'FETCH'
#!/bin/bash
echo called >> "$(dirname "$0")/../fetch-calls"
echo "fetch: offline" >&2
exit 1
FETCH
chmod +x engine/fetch.sh
echo 'int a = 1;' > core/a.cc
git add -A
git commit -q -m c0
c0=$(git rev-parse HEAD)
echo 'int a = 2;' > core/a.cc
git add -A
git commit -q -m c1
c1=$(git rev-parse HEAD)
echo "$c1" > "$scratch/newest"

folder=$repo/app/.deps/prebuilt/0123abcd
mkdir -p "$folder/Chromium" "$folder/Chromium.app"
engine=$folder/Chromium
[ "$link" = engine ] || engine=$folder/Chromium.app

run() {
  rm -f fetch-calls
  tools/engine-changes.sh > "$scratch/out" 2> "$scratch/err"
  status=$?
}
expect() {
  if [ "$status" != "$1" ]; then
    echo "engine-changes-test: $2: exit $status, not $1: $(cat "$scratch/err")"
    failed=1
  fi
}
no_network() {
  if [ -e fetch-calls ]; then
    echo "engine-changes-test: $1: it called fetch.sh."
    failed=1
  fi
}
names() {
  if ! grep -qx "$1" "$scratch/out"; then
    echo "engine-changes-test: $2: the output lacks $1: $(cat "$scratch/out")"
    failed=1
  fi
}

# The recorded commit, with the newest engine one fetch.sh would now pick being c1.
echo "$c0" > "$folder/commit"
ln -sfn "$engine" "app/.deps/$link"
run
expect 0 "a linked engine with a record"
no_network "a linked engine with a record"
names "$c0" "a linked engine with a record names the linked engine, not the newest"
names core/a.cc "a linked engine with a record diffs from its commit"

if [ "$link" = engine ]; then
  rm "app/.deps/engine"
  mkdir app/.deps/engine
  echo "$engine" > app/.deps/engine/.from
  run
  expect 0 "a copied engine (Windows) with a record"
  no_network "a copied engine (Windows) with a record"
  names "$c0" "a copied engine (Windows) names the source's commit"
  rm -rf app/.deps/engine
  ln -sfn "$engine" "app/.deps/$link"
fi

# No record: the old way, which says so, and fails offline.
rm "$folder/commit"
run
expect 1 "an engine with no record, offline"
if [ ! -e fetch-calls ]; then
  echo "engine-changes-test: an engine with no record: it didn't ask fetch.sh."
  failed=1
fi
grep -q 'no commit record' "$scratch/err" || {
  echo "engine-changes-test: an engine with no record: it didn't say so on stderr."
  failed=1
}

# No record, and fetch.sh with the network.
cat > engine/fetch.sh <<FETCH
#!/bin/bash
echo called >> "\$(dirname "\$0")/../fetch-calls"
echo $c1
FETCH
run
expect 0 "an engine with no record, online"
names "$c1" "an engine with no record takes fetch.sh's"

[ "$failed" = 0 ] && echo "engine-changes-test: engine-changes.sh reads the linked engine's recorded commit, with no network."
exit "$failed"
