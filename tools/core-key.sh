#!/bin/bash
# An engine's core key: a hash of what its core is built from, which is
# core/, engine/series and engine/patches (but their *.md) and the Chromium
# version engine/pins.ini names. Any two commits with one key build the same
# core, whatever their history, so engine/fetch.sh takes an engine published
# under HEAD's key from a rebased or unrelated commit without a rebuild.
#
#   core-key.sh [<rev>]                    the key of <rev> (HEAD)
#   core-key.sh --tag <os> [<rev>]         the tag that publishes <rev>'s engine
#                                          under its key: engine-<os>-key-<key>-<commit>
#   core-key.sh --built <os> [<rev>]       of git ls-remote's tags on stdin, the
#                                          commits whose <os> engine has <rev>'s key
set -euo pipefail

usage() {
  echo "usage: core-key.sh [<rev>], core-key.sh --tag <os> [<rev>] or core-key.sh --built <os> [<rev>] < tags" >&2
  exit 2
}

mode=key
os=
case ${1:-} in
--tag | --built)
  mode=${1#--}
  os=${2:-}
  case $os in '' | *[!a-z]*) usage ;; esac
  shift 2
  ;;
-*) usage ;;
esac
[ $# -le 1 ] || usage
rev=${1:-HEAD}
cd "$(dirname "$0")/.."

commit=$(git rev-parse -q --verify "$rev^{commit}") || { echo "core-key: no commit $rev." >&2; exit 2; }
version=$(git config --blob "$commit:engine/pins.ini" chromium.version) ||
  { echo "core-key: ${commit:0:12}'s engine/pins.ini names no chromium.version." >&2; exit 2; }
# Blob ids hash the committed bytes, so the key is one on every OS, whatever
# the checkout does to line endings.
key=$({
  echo "chromium $version"
  git ls-tree -r --full-tree "$commit" -- core engine/series engine/patches | sed '/\.md"\{0,1\}$/d'
} | git hash-object --no-filters --stdin | cut -c1-16)

case $mode in
key) echo "$key" ;;
tag) echo "engine-$os-key-$key-$commit" ;;
built) sed -n "s|^[0-9a-f]*[[:space:]]*refs/tags/engine-$os-key-$key-\([0-9a-f]\{40\}\)$|\1|p" | sort -u ;;
esac
