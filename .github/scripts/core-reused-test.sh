#!/bin/bash
# Runs core-reused.sh against canned API answers: a fake gh returns each endpoint’s fixture.
set -uo pipefail
here=$(cd "$(dirname "$0")/../.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -p "$scratch/bin"
tree=0123456789abcdef0123456789abcdef01234567
fails=0

cat > "$scratch/bin/gh" <<'EOF'
#!/bin/bash
# gh api [-X GET] [--paginate] <endpoint> [-f k=v ...]
endpoint=
shift
while [ $# -gt 0 ]; do
  case $1 in
  -X | -f) shift ;;
  --paginate) ;;
  *) endpoint=$1 ;;
  esac
  shift
done
endpoint=${endpoint%%\?*}
file=$FIXTURES/$(echo "$endpoint" | tr '/' '_')
[ -f "$file" ] || exit 1
[ -f "$FIXTURES/broken" ] && [ "$endpoint" = "$(cat "$FIXTURES/broken")" ] && exit 1
cat "$file"
EOF
chmod +x "$scratch/bin/gh"

# fixture <name> <run event> <job json patch> ...: one candidate run, 7, made at 10:05, its job running 10:00-10:10.
fixture() {
  local f=$scratch/fx-$1
  rm -rf "$f"
  mkdir -p "$f"
  local event=$2 path=${3:-.github/workflows/pr.yml} repo_id=${4:-42} wf=${5:-9}
  local steps=${6:-'[{"name":"Compile the full core","conclusion":"success"},{"name":"Check against the pack","conclusion":"skipped"},{"name":"Run ./.github/actions/tree-proof","conclusion":"success"}]'}
  local conclusion=${7:-success} name=${8:-Core on Linux} made=${9:-2026-12-12T10:05:00Z} expired=${10:-false}
  local aname=${11:-proven-ci-core_linux-$tree} arepo=${12:-42}
  echo "{\"workflow_id\":9}" > "$f/repos_o_r_actions_runs_100"
  cat > "$f/repos_o_r_actions_artifacts" <<JSON
{"artifacts":[{"name":"$aname","expired":$expired,"created_at":"$made","workflow_run":{"id":7,"head_repository_id":$arepo}}]}
JSON
  echo "{\"workflow_id\":$wf,\"path\":\"$path\",\"event\":\"$event\",\"head_repository\":{\"id\":$repo_id}}" > "$f/repos_o_r_actions_runs_7"
  cat > "$f/repos_o_r_actions_runs_7_jobs" <<JSON
{"jobs":[{"id":1,"name":"$name","conclusion":"$conclusion","started_at":"2026-12-12T10:00:00Z","completed_at":"2026-12-12T10:10:00Z","steps":$steps}]}
JSON
}

# expect <case> <want: run id or empty> <fixture>
expect() {
  local got
  got=$(FIXTURES=$scratch/fx-$3 PATH=$scratch/bin:$PATH GITHUB_REPOSITORY=o/r GITHUB_REPOSITORY_ID=42 GITHUB_RUN_ID=100 \
    bash "$here/.github/scripts/core-reused.sh" "${4-$tree}" 2>/dev/null)
  if [ "$got" = "$2" ]; then
    echo "ok: $1"
  else
    echo "FAIL: $1: got '$got', want '$2'" >&2
    fails=$((fails + 1))
  fi
}

fixture pr-full pull_request
expect "a same-repo pull request that compiled the core in full is reused" 7 pr-full
fixture queue merge_group
expect "a merge group's check is reused" 7 queue
fixture queue-pack merge_group .github/workflows/pr.yml 42 9 '[{"name":"Check against the pack","conclusion":"success"},{"name":"Run ./.github/actions/tree-proof","conclusion":"success"}]'
expect "a merge group's whole check against the pack is reused" 7 queue-pack

fixture pr-partial pull_request .github/workflows/pr.yml 42 9 '[{"name":"Check against the pack","conclusion":"success"},{"name":"Run ./.github/actions/tree-proof","conclusion":"success"}]'
expect "a pull request's check of only its changed files is not reused" '' pr-partial
fixture fork pull_request .github/workflows/pr.yml 99
expect "a run from a fork is not reused" '' fork
fixture fork-artifact pull_request .github/workflows/pr.yml 42 9 '' success 'Core on Linux' 2026-12-12T10:05:00Z false proven-ci-core_linux-$tree 99
expect "an artifact from a fork's run is not reused" '' fork-artifact
fixture other-path pull_request .github/workflows/extras.yml
expect "another workflow's run is not reused" '' other-path
fixture other-wf pull_request .github/workflows/pr.yml 42 8
expect "another workflow id is not reused" '' other-wf
fixture failed pull_request .github/workflows/pr.yml 42 9 '' failure
expect "a job that failed is not reused" '' failed
fixture failed-step merge_group .github/workflows/pr.yml 42 9 '[{"name":"Compile the full core","conclusion":"failure"},{"name":"Run ./.github/actions/tree-proof","conclusion":"success"}]'
expect "a job with a failed step is not reused" '' failed-step
fixture cancelled merge_group .github/workflows/pr.yml 42 9 '' cancelled
expect "a cancelled job is not reused" '' cancelled
fixture no-proof merge_group .github/workflows/pr.yml 42 9 '[{"name":"Compile the full core","conclusion":"success"},{"name":"Run ./.github/actions/tree-proof","conclusion":"skipped"}]'
expect "a job whose tree proof was skipped is not reused" '' no-proof
fixture other-job pull_request .github/workflows/pr.yml 42 9 '' success "Core's Mac syntax"
expect "another job of the run is not reused" '' other-job
fixture stale pull_request .github/workflows/pr.yml 42 9 '' success 'Core on Linux' 2026-12-13T10:05:00Z
expect "an artifact made after the job ended is not reused" '' stale
fixture early pull_request .github/workflows/pr.yml 42 9 '' success 'Core on Linux' 2026-12-12T09:59:59Z
expect "an artifact made before the job started is not reused" '' early
fixture expired pull_request .github/workflows/pr.yml 42 9 '' success 'Core on Linux' 2026-12-12T10:05:00Z true
expect "an expired artifact is not reused" '' expired
fixture renamed pull_request .github/workflows/pr.yml 42 9 '' success 'Core on Linux' 2026-12-12T10:05:00Z false proven-ci-core_linux-ffffffffffffffffffffffffffffffffffffffff
expect "an artifact of another tree is not reused" '' renamed
fixture dispatch-event schedule
expect "a run on an event that doesn't check a tree is not reused" '' dispatch-event

fixture corrupt pull_request
echo 'not json' > "$scratch/fx-corrupt/repos_o_r_actions_runs_7_jobs"
expect "an unreadable job list is not reused" '' corrupt
fixture corrupt-run pull_request
echo '{"workflow_id":' > "$scratch/fx-corrupt-run/repos_o_r_actions_runs_7"
expect "an unreadable run is not reused" '' corrupt-run
fixture corrupt-list pull_request
echo '[' > "$scratch/fx-corrupt-list/repos_o_r_actions_artifacts"
expect "an unreadable artifacts' list is not reused" '' corrupt-list
fixture corrupt-id pull_request
sed -i.bak 's/"id":7/"id":"7; x"/' "$scratch/fx-corrupt-id/repos_o_r_actions_artifacts"
expect "a run id that isn't a number is not reused" '' corrupt-id
fixture none pull_request
rm "$scratch/fx-none/repos_o_r_actions_artifacts"
expect "an artifacts' list that can't be read is not reused" '' none
fixture empty pull_request
expect "no tree is not reused" '' empty ''
expect "a tree that isn't hex is not reused" '' empty 'main'
expect "a tree of the wrong length is not reused" '' empty 0123

[ "$fails" = 0 ] || { echo "$fails failed." >&2; exit 1; }
echo "All passed."
