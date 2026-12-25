#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH=$PWD/.deps/bin:$PATH
out=.deps/src/out/${BUILD_OUT:-Release}
if [ "${1:-}" = dev ]; then
  out=.deps/src/out/Dev
  shift
fi
case ${1:-} in -*) echo "usage: build.sh [dev] [target ...]" >&2 && exit 2 ;; esac
[ $# -gt 0 ] || set -- chrome
. ./tree.sh
apply_series .deps/src mac
ninja -C "$out" build.ninja >/dev/null
sccache_build_env "$out/args.gn"
if [ -n "${ENGINE_SHARD:-}" ]; then
  python3 -I ../tools/engine-cache.py probe "$out" mac
fi
export PYTHON_CPU_COUNT=2
jobs=${BUILD_JOBS:-$(($(sysctl -n hw.memsize) / (3 << 30)))}
# The app binds to its own checkout's core/public/browser_core.h, and its build checks that the
# engine was built from the same one (app/build.rs): the copy kept beside Chromium.app. It's taken
# before the build, so an edit made during it isn't recorded as built.
# Object workers never finish chrome and must not record a complete build.
if [ -z "${ENGINE_SHARD:-}" ] && [[ " $* " == *" chrome "* ]]; then
  cp .deps/src/browser_core/public/browser_core.h "$out/browser_core.h.part"
  engine_build "$out" "$jobs" "$@"
  mv "$out/browser_core.h.part" "$out/browser_core.h.built"
else
  engine_build "$out" "$jobs" "$@"
fi
