#!/bin/bash
# Tags the engine release engine-<os>-<commit> with its commit's core key
# (tools/core-key.sh --tag), so engine/fetch.sh serves it to every commit with
# that core. The tag points where the release's own tag does. The engine
# workflows and tools/mac-engine-publish.sh run it after their upload; run it
# with a commit to key an engine published before core keys.
set -euo pipefail
os=${1:-}
case $os in mac | linux | windows) ;; *)
  echo "usage: engine-key-publish.sh mac|linux|windows [<commit>]" >&2
  exit 2
  ;;
esac
cd "$(dirname "$0")/.."
commit=$(git rev-parse --verify "${2:-HEAD}^{commit}")
repo=$(git config -f engine/prebuilt.ini prebuilt.repository)
repo=${repo#https://github.com/}
tag=engine-$os-${commit:0:12}
keyed=$(tools/core-key.sh --tag "$os" "$commit")
if gh api "repos/$repo/git/ref/tags/$keyed" --silent 2>/dev/null; then
  echo "engine-key-publish: $tag already has its key tag, $keyed."
  exit 0
fi
sha=$(gh api "repos/$repo/git/ref/tags/$tag" --jq .object.sha) ||
  { echo "engine-key-publish: $repo has no release $tag." >&2; exit 1; }
gh api "repos/$repo/git/refs" -f ref="refs/tags/$keyed" -f sha="$sha" --silent
echo "engine-key-publish: tagged $tag with its core key, $keyed."
