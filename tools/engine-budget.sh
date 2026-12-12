#!/bin/bash
# Runs a command (a build) until $BUILD_DEADLINE (epoch seconds, set by .github/actions/engine-runner),
# then stops it with INT, as ninja finishes its running steps on one. A hosted runner's job ends at 6
# hours; stopping first leaves time to report cache stats. Exits 124 when it stopped the command,
# else the command's status.
set -uo pipefail
[ $# -ge 1 ] || { echo "usage: engine-budget.sh <command> [argument...]" >&2 && exit 2; }
[ -n "${BUILD_DEADLINE:-}" ] || exec "$@"
left=$((BUILD_DEADLINE - $(date +%s)))
[ "$left" -gt 60 ] || left=60
until_time=$(( $(date +%s) + left ))
status=0
timeout -k 5m -s INT "$left" "$@" || status=$?
if [ "$status" = 124 ] && [ "$(date +%s)" -ge "$until_time" ]; then
  if [ "${ENGINE_CACHE_PROBE:-}" = 1 ] && [ -n "${SCCACHE_BUCKET:-}" ] && [ "${ILO_SCCACHE:-}" != 0 ]; then
    python3 -I "$(dirname "$0")/engine-cache.py" progress | tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}" ||
      echo "::warning::Could not measure progress. No automatic retry."
  fi
  msg="The build ran out of its time slice before it finished. "
  if [ -n "${SCCACHE_BUCKET:-}" ]; then
    msg+="Check the sccache summary before dispatching again on this ref. Only cached compilations can be reused."
  else
    msg+="No SCCACHE_BUCKET secret is set, so nothing was kept: set the sccache secrets (engine/README.md) before dispatching again."
  fi
  echo "::error::$msg"
  echo "$msg" >> "${GITHUB_STEP_SUMMARY:-/dev/null}"
fi
exit "$status"
