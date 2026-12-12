#!/bin/bash
# Called only after the scheduled job opens a clean point-release PR. Derive
# the matrix from the exact pins-only child of main, never from PR input.
set -euo pipefail
base=${GITHUB_SHA:?}
[ "$(git rev-parse HEAD^)" = "$base" ] || exit 0
[ "$(git diff --name-only "$base" HEAD)" = engine/pins.ini ] || exit 0
pin() { git config --blob "$1:engine/pins.ini" "$2"; }
version=$(pin HEAD chromium.version)
old=$(pin "$base" chromium.version)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 0
[ "${version%%.*}" = "${old%%.*}" ] || exit 0

targets=()
for platform in portablelinux windows; do
  key=ungoogled-chromium-$platform.tag
  tag=$(pin HEAD "$key")
  before=$(pin "$base" "$key")
  [ "$tag" != "$before" ] && [ "${tag%-*}" = "$version" ] && [ "${tag%%.*}" = "${before%%.*}" ] || continue
  if [ "$platform" = windows ]; then
    [ "${HAS_WINDOWS:-}" = true ] || continue
    targets+=(windows)
  else
    targets+=(linux)
  fi
done
[ "${#targets[@]}" -gt 0 ] || exit 0
# Missing API data is never a reason to start extra work.
if ! gh api "repos/$GITHUB_REPOSITORY/actions/workflows/engine.yml/runs?per_page=100" |
  jq -e '(.workflow_runs | length) > 0 and all(.workflow_runs[]; (.id | tostring) == $ENV.GITHUB_RUN_ID or .status == "completed")' >/dev/null; then
  echo "Skipping prebuild. Could not confirm idle Engine runners." >&2
  exit 0
fi
echo "sha=$(git rev-parse HEAD)"
printf '%s\n' "${targets[@]}" | jq -Rrsc '"targets=" + (split("\n")[:-1] | tojson)'
