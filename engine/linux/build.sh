#!/bin/bash
set -euo pipefail
[ $# -ge 1 ] || { echo "usage: build.sh <work directory> [target...]" >&2 && exit 2; }
out=$1/src/out/Default
targets=("${@:2}")
[ ${#targets[@]} -gt 0 ] || targets=(chrome chrome_crashpad_handler)
. "$(dirname "$0")/../tree.sh"
apply_series "$1/src"
[ -f "$out/build.ninja" ] || (cd "$1/src" && out/Default/gn gen out/Default)
ninja -C "$out" build.ninja >/dev/null
sccache_build_env "$out/args.gn"
if [ "${ENGINE_CACHE_PROBE:-}" = 1 ] && [ -n "${SCCACHE_BUCKET:-}" ] && [ "${ILO_SCCACHE:-}" != 0 ]; then
  python3 -I "$engine/../tools/engine-cache.py" probe "$out" linux
fi
export PYTHON_CPU_COUNT=2 RUSTC_BOOTSTRAP=1
export RUSTFLAGS="${RUSTFLAGS:-} -Clink-args=-Wl,-z,origin -Clink-args=-Wl,-rpath,\$ORIGIN/../lib"
jobs=${BUILD_JOBS:-$(($(awk '/^MemTotal:/ { print $2 }' /proc/meminfo) / (3 << 20)))}
engine_build "$out" "$jobs" "${targets[@]}"
