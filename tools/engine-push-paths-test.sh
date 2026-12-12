#!/bin/bash
# Main's push builds the Windows engine when a file matching engine.yml's path
# filter changed and tools/engine-changed.sh finds no published engine with the
# same inputs. So every file the filter matches must be an input of
# engine-changed.sh: one that isn't would be skipped as "same" after it changed.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
failed=0

filter=$(grep -m1 -oE "'\^\(engine/\(pins[^']*'" .github/workflows/engine.yml | tr -d "'")
if [ -z "$filter" ]; then
  echo "engine-push-paths-test: engine.yml's windows-cross-changes path filter is gone."
  exit 1
fi
# Inspect the Windows push arm itself. Piping the full job to grep -q can
# terminate awk with SIGPIPE under pipefail once the workflow grows.
if ! awk '
  /^  windows-cross-changes:/ { job = 1 }
  /^  windows-cross:/ { job = 0 }
  job && /elif .*push/ { push = 1 }
  job && push && /tools\/engine-changed.sh windows/ { found = 1 }
  END { exit !found }
' .github/workflows/engine.yml; then
  echo "engine-push-paths-test: the push branch no longer reads engine-changed.sh."
  failed=1
fi

# Same list as engine-changed.sh's `inputs=(...)` for windows.
script=$(awk '/^inputs=\(/,/\)$/' tools/engine-changed.sh | sed 's/^inputs=(//; s/)$//')
own=engine/windows/cross
eval "inputs=($script)"
inputs=("${inputs[@]/\$own/$own}")
inputs=("${inputs[@]/#\"\$own\"/$own}")

covered=$(git ls-files -- "${inputs[@]}")
count=0
while IFS= read -r file; do
  [ -n "$file" ] || continue
  printf '%s\n' "$file" | grep -qE "$filter" || continue
  count=$((count + 1))
  if ! printf '%s\n' "$covered" | grep -qxF "$file"; then
    echo "engine-push-paths-test: $file triggers the push build but isn't an engine-changed.sh input."
    failed=1
  fi
done < <(git ls-files)

# Packaging-only inputs must be in the filter and the inputs.
for file in app/platform/windows/package/Assets/woven.ico engine/icons.py; do
  printf '%s\n' "$file" | grep -qE "$filter" || { echo "engine-push-paths-test: the filter misses $file."; failed=1; }
  printf '%s\n' "$covered" | grep -qxF "$file" || { echo "engine-push-paths-test: engine-changed.sh ignores $file."; failed=1; }
done
git ls-files --error-unmatch "$own"/* > /dev/null 2>&1 &&
  { printf '%s\n' "$covered" | grep -q "^$own/" || { echo "engine-push-paths-test: engine-changed.sh ignores $own."; failed=1; }; }

[ "$failed" = 0 ] && echo "ok: $count files the push filter matches are all engine-changed.sh inputs"
exit "$failed"
