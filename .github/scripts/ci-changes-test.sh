#!/bin/bash
set -euo pipefail

here=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

mkdir -p "$scratch/.github/scripts" "$scratch/tools" "$scratch/core/public" "$scratch/site" "$scratch/app"
cp "$here/.github/scripts/ci-changes.sh" "$scratch/.github/scripts/"
cp "$here/.github/scripts/ci-changes.cjs" "$scratch/.github/scripts/"
cp "$here/tools/core-same.sh" "$scratch/tools/"
cp "$here/core/public/browser_core.h" "$scratch/core/public/"
printf 'site\n' > "$scratch/site/index.html"
printf 'app\n' > "$scratch/app/main.rs"
printf 'int x = 1;\n' > "$scratch/core/tab.cc"

cd "$scratch"
git init -q -b main
git config user.name check
git config user.email check@example.test
git add -A
git commit -q -m init
m0=$(git rev-parse HEAD)
git update-ref refs/remotes/origin/main "$m0"

run_case() {
  local name=$1 want_jobs=$2 want_abi=$3
  shift 3
  local out=$scratch/out
  rm -f "$out"
  env "$@" GITHUB_OUTPUT="$out" bash .github/scripts/ci-changes.sh >/dev/null
  local got_jobs got_abi
  got_jobs=$(awk -F= '$1 != "abi_breaking" && $2 == "true" { print $1 }' "$out" | LC_ALL=C sort | paste -sd, -)
  got_abi=$(awk -F= '$1 == "abi_breaking" { print $2 }' "$out")
  if [ "$got_jobs" != "$want_jobs" ] || [ "$got_abi" != "$want_abi" ]; then
    echo "FAIL: $name: got jobs=[$got_jobs] abi=[$got_abi], want jobs=[$want_jobs] abi=[$want_abi]" >&2
    exit 1
  fi
  echo "ok: $name"
}

git checkout -q -b feat/site "$m0"
printf 'v1\n' >> site/index.html
git commit -q -am 'site v1'
b1=$(git rev-parse HEAD)

git checkout -q main
printf 'app v2\n' >> app/main.rs
printf 'int y = 2;\n' >> core/tab.cc
perl -0777 -i -pe 's/BC_EXPORT void bc_quit\(void\);/BC_EXPORT void bc_quit(void);\nBC_EXPORT void bc_probe_break(void);/' core/public/browser_core.h
git commit -q -am 'main changes app and core ABI'
m1=$(git rev-parse HEAD)
git update-ref refs/remotes/origin/main "$m1"

git checkout -q feat/site
git merge -q --no-edit main
b2=$(git rev-parse HEAD)
printf 'v2\n' >> site/index.html
git commit -q -am 'site v2'
b3=$(git rev-parse HEAD)

run_case "branch push merging main and touching site runs site only and ignores main's ABI break" \
  "site" "false" \
  EVENT_NAME=push GITHUB_REF=refs/heads/feat/site BEFORE_SHA="$m0"

run_case "branch push after earlier site commit merging main and touching site runs site only" \
  "site" "false" \
  EVENT_NAME=push GITHUB_REF=refs/heads/feat/site BEFORE_SHA="$b1"

git checkout -q "$b2"
run_case "branch push that only merges main runs nothing and ignores main's ABI break" \
  "" "false" \
  EVENT_NAME=push GITHUB_REF=refs/heads/feat/site BEFORE_SHA="$b1"

run_case "first push to branch that touched site and merged main runs site only" \
  "site" "false" \
  EVENT_NAME=push GITHUB_REF=refs/heads/feat/site BEFORE_SHA=0000000000000000000000000000000000000000

git checkout -q main
git checkout -q -b pr-merge "$m1"
git merge -q --no-ff --no-edit "$b3"
run_case "pull_request merge commit runs site only" \
  "site" "false" \
  EVENT_NAME=pull_request GITHUB_REF=refs/pull/1/merge BEFORE_SHA=""

git checkout -q -b feat/app "$m1"
printf 'app v3\n' >> app/main.rs
perl -0777 -i -pe 's/BC_EXPORT void bc_quit\(void\);/BC_EXPORT void bc_quit(void);\nBC_EXPORT void bc_queue_break(void);/' core/public/browser_core.h
git commit -q -am 'app v3 breaks ABI'
p2=$(git rev-parse HEAD)
git checkout -q -b gh-readonly-queue/main/pr-2 "$m1"
git merge -q --no-ff --no-edit "$b3"
git merge -q --no-ff --no-edit "$p2"
run_case "merge group diffs its base, so it covers every PR in the batch" \
  "app_linux,app_mac,check_scripts,core_linux,mac_syntax,site" "true" \
  EVENT_NAME=merge_group GITHUB_REF=refs/heads/gh-readonly-queue/main/pr-2 BEFORE_SHA="" MERGE_GROUP_BASE_SHA="$m1"
got_queued=$(awk -F= '$1 == "queued_heads" { print $2 }' "$scratch/out" | tr ' ' '\n' | LC_ALL=C sort | paste -sd, -)
want_queued=$(printf '%s\n' "$b3" "$p2" | LC_ALL=C sort | paste -sd, -)
got_abi_heads=$(awk -F= '$1 == "abi_heads" { print $2 }' "$scratch/out")
if [ "$got_queued" != "$want_queued" ] || [ "$got_abi_heads" != "$p2" ]; then
  echo "FAIL: merge group heads: got queued=[$got_queued] abi=[$got_abi_heads], want queued=[$want_queued] abi=[$p2]" >&2
  exit 1
fi
echo "ok: merge group names each PR's head and only the ABI breaker's"

git checkout -q main
run_case "push to main still diffs BEFORE_SHA..HEAD" \
  "app_linux,app_mac,check_scripts,core_linux,mac_syntax" "true" \
  EVENT_NAME=push GITHUB_REF=refs/heads/main BEFORE_SHA="$m0"

git checkout -q -b feat/abi-break "$m0"
perl -0777 -i -pe 's/BC_EXPORT void bc_quit\(void\);/BC_EXPORT void bc_quit(void);\nBC_EXPORT void bc_branch_break(void);/' core/public/browser_core.h
git commit -q -am 'branch breaks ABI'
a1=$(git rev-parse HEAD)
git checkout -q main
printf 'main doc\n' > site/from-main.html
git add site/from-main.html
git commit -q -m 'main adds site file'
m2=$(git rev-parse HEAD)
git update-ref refs/remotes/origin/main "$m2"
git checkout -q feat/abi-break
git merge -q --no-edit -X ours main
run_case "branch that broke ABI stays abi_breaking after merging main" \
  "" "true" \
  EVENT_NAME=push GITHUB_REF=refs/heads/feat/abi-break BEFORE_SHA="$a1"

git checkout -q -b feat/windows-line "$m2"
printf 'fn keys() -> bool { cfg!(target_os = "windows") }\n' >> app/main.rs
git commit -q -am 'app names windows'
run_case "an app change to a line that names Windows runs UI on Windows" \
  "app_linux,app_mac,app_windows" "false" \
  EVENT_NAME=pull_request GITHUB_REF=refs/pull/3/merge BEFORE_SHA=""

git checkout -q -b feat/no-windows-line "$m2"
printf 'fn other() {}\n' >> app/main.rs
git commit -q -am 'app names no windows'
run_case "an app change that names no Windows code leaves UI on Windows out" \
  "app_linux,app_mac" "false" \
  EVENT_NAME=pull_request GITHUB_REF=refs/pull/4/merge BEFORE_SHA=""

# An app-only branch that merges a main with core changes never starts the core's jobs (#3719).
git checkout -q -b scratch/drain-app "$m0"
printf 'app drain\n' > app/drain.rs
git add app/drain.rs
git commit -q -m 'app only'
git merge -q --no-edit main
none_core() {
  if grep -qE '^(core_linux|mac_syntax)=true$' "$scratch/out"; then
    echo "FAIL: $1 started a core job" >&2
    exit 1
  fi
}
run_case "a new app-only branch that merged main's core changes runs no core job" \
  "app_linux,app_mac" "false" \
  EVENT_NAME=push GITHUB_REF=refs/heads/scratch/drain-app BEFORE_SHA=0000000000000000000000000000000000000000
none_core "the new branch"
git checkout -q -b pr-app-merge "$m2"
git merge -q --no-ff --no-edit scratch/drain-app
run_case "a pull request of an app-only branch that merged main runs no core job" \
  "app_linux,app_mac" "false" \
  EVENT_NAME=pull_request GITHUB_REF=refs/pull/5/merge BEFORE_SHA=""
none_core "the pull request"
