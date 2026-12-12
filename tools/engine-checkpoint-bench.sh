#!/bin/bash
# Time the lower bound for moving a Chromium output tree between runners.
# Read-only. Never store an output tree (in particular, a Windows SDK) in CI.
set -euo pipefail
out=${1:?usage: engine-checkpoint-bench.sh path/to/out/Default}
cd "$out"
start=$(date +%s)
bytes=$(tar -cf - obj gen .ninja_log .ninja_deps | zstd -q -1 -T2 | wc -c)
printf 'Output checkpoint: %d bytes compressed in %d s before transfer and restore.\n' "$bytes" "$(( $(date +%s) - start ))"
