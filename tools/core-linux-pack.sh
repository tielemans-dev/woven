#!/bin/bash
# The core's Linux syntax pack (engine/core_syntax.py) that stands for this checkout's HEAD.
#
# prune: keeps the most recently created main ccache, even when two producers finish together.
# find [--producer]: prints "<run> <sha> <name>" of the newest trusted pack of the pinned Chromium
#   whose commit generated headers from what HEAD has, and exits 0; or prints why there's none and
#   exits 1. Trusted is our own repository's Engine (engine.yml: a push, schedule or dispatch) or
#   Core pack on Linux run (engine-linux.yml: on main alone), never a pull request's or merge
#   group's. --producer, for engine-linux.yml deciding whether to make one, also counts a change to
#   the engine's patches or to core_syntax.py, which a check follows but a fresh pack follows better.
# stale <sha> [--producer]: prints what changed since <sha> that a pack made at <sha> can't follow.
#
# Needs gh (GH_TOKEN, GITHUB_REPOSITORY) and git; CORE_LINUX_PACK_TRIES (5) caps the packs tried.
set -uo pipefail

FOLLOWS_NOT='^engine/(pins\.ini|args\.gn|tree\.sh|check-linux\.sh|linux/|patches/ungoogled-chromium-portablelinux/)|^(core|engine/patches)/(.*/)?[^/]*\.(mojom|proto|pdl|idl|json5|gni?)$|^engine/patches/(.*/)?BUILD\.gn$'
CORE_GN='^core/(.*/)?BUILD\.gn$'
PRODUCER_REFRESHES='^engine/(series$|patches/|core_syntax\.py$)'

stale() {
  local sha=$1 producer=${2:-} paths changed gn
  paths=$(git diff --name-only "$sha" HEAD) || return 2
  # A core BUILD.gn that only adds or drops plain .cc/.h sources leaves the pack as good as it was:
  # the check compiles a new file with the core's flags and notes a dropped one. (FOLLOWS_NOT's .gn
  # would take every core BUILD.gn, which is why they're left to the loop.)
  changed=$(grep -E "$FOLLOWS_NOT" <<<"$paths" | grep -vE "$CORE_GN")
  [ -z "$producer" ] || changed+=$'\n'$(grep -E "$PRODUCER_REFRESHES" <<<"$paths")
  for gn in $(grep -E "$CORE_GN" <<<"$paths"); do
    git diff -U0 "$sha" HEAD -- "$gn" | python3 -I "$(dirname "$0")/../engine/core_syntax.py" plain-sources ||
      changed+=$'\n'$gn
  done
  sed '/^$/d' <<<"$changed" | sort -u
}

trusted() {
  gh api "repos/$GITHUB_REPOSITORY/actions/runs/$1" | jq -r '
    .head_repository.full_name == $ENV.GITHUB_REPOSITORY and (
      .path == ".github/workflows/engine.yml" and (.event == "push" or .event == "schedule" or .event == "workflow_dispatch")
      or .path == ".github/workflows/engine-linux.yml" and .head_branch == "main"
        and (.event == "push" or .event == "schedule" or .event == "workflow_dispatch"))'
}

find_pack() {
  local producer=${1:-} name version tries=${CORE_LINUX_PACK_TRIES:-5} artifact run sha changed first=
  version=$(git config -f engine/pins.ini chromium.version) || { echo "engine/pins.ini names no Chromium version."; return 1; }
  name=engine-linux-core-$version
  for artifact in $(gh api "repos/$GITHUB_REPOSITORY/actions/artifacts?name=$name&per_page=20" \
    --jq '.artifacts[] | select(.expired | not) | "\(.workflow_run.id),\(.workflow_run.head_sha)"'); do
    run=${artifact%,*} sha=${artifact#*,}
    [ "$(trusted "$run")" = true ] || continue
    [ "$tries" -gt 0 ] || break
    tries=$((tries - 1))
    if ! git cat-file -e "$sha^{commit}" 2>/dev/null && ! git fetch -q --depth=1 --no-tags origin "$sha"; then
      [ -n "$first" ] || first="The pack's commit, $sha, can't be fetched."
      continue
    fi
    if ! changed=$(stale "$sha" "$producer"); then
      [ -n "$first" ] || first="The pack's commit, $sha, can't be compared with this head."
      continue
    fi
    if [ -z "$changed" ]; then
      echo "$run $sha $name"
      return 0
    fi
    changed=$(tr '\n' ' ' <<<"$changed")
    [ -n "$first" ] || first="Since the newest pack's commit, $sha, this changes what the pack can't follow: $changed"
  done
  [ -n "$first" ] || first="No trusted Engine on Linux or Core pack on Linux run has packed the core's headers for Chromium $version."
  echo "$first"
  return 1
}

usage() {
  echo "usage: core-linux-pack.sh find [--producer] | stale <sha> [--producer]" >&2
  exit 2
}
case ${1:-}:$# in
  prune:1)
    # A concurrent main job may have saved a newer cache. Never delete that job's seed.
    gh api --paginate "repos/$GITHUB_REPOSITORY/actions/caches?key=core-linux-ccache-&ref=refs/heads/main&per_page=100" |
      jq -sr '[.[].actions_caches[]] | sort_by(.created_at, .id) | .[:-1][] | .id' |
      while read -r id; do gh api -X DELETE "repos/$GITHUB_REPOSITORY/actions/caches/$id" --silent || true; done
    ;;
  find:1) find_pack ;;
  find:2) [ "$2" = --producer ] || usage; find_pack producer ;;
  stale:2) stale "$2" ;;
  stale:3) [ "$3" = --producer ] || usage; stale "$2" producer ;;
  *) usage ;;
esac
