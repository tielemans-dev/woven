#!/bin/bash
# Prints the id of a run whose "Core on Linux" job already did this exact Git tree's whole check, or prints
# nothing. Nothing is always safe: the job then runs in full. Usage: core-reused.sh <tree>
#
# Only run and job records from the API are trusted, never an artifact's contents. The artifact's name
# (proven-ci-core_linux-<tree>) only finds candidate runs; a candidate counts when
#   - its workflow is this one (same workflow id, and the path .github/workflows/pr.yml), from this
#     repository's own branch (a fork's pull request never counts), on an event that checks a whole tree;
#   - one job of it, "Core on Linux", succeeded, with no step failed and its tree-proof step succeeded;
#   - that job did the whole check: it compiled the core (the "Compile the full core" step ran), or it was not a
#     pull request, whose check without a compile can cover just the changed files (--changed);
#   - the artifact was made while that job ran, so it is that job's and no later run's.
# Any read that fails, or any answer that isn't plain, ends in nothing.
# shellcheck disable=SC2016
set -uo pipefail
tree=${1:-}
say() {
  echo "core-reused: $*" >&2
  [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "$*" >> "$GITHUB_STEP_SUMMARY"
}
none() {
  say "Core on Linux runs in full: $*"
  exit 0
}
case $tree in
*[!0-9a-f]* | '') none "no Git tree was given." ;;
esac
[ "${#tree}" = 40 ] || [ "${#tree}" = 64 ] || none "the tree, '$tree', is not a Git tree id."
[ -n "${GITHUB_REPOSITORY:-}" ] && [ -n "${GITHUB_REPOSITORY_ID:-}" ] && [ -n "${GITHUB_RUN_ID:-}" ] ||
  none "the repository or run isn't known."

repo=$GITHUB_REPOSITORY
workflow=$(gh api "repos/$repo/actions/runs/$GITHUB_RUN_ID" | jq -r .workflow_id) || none "this run couldn't be read."
case $workflow in
*[!0-9]* | '') none "this run's workflow isn't a number." ;;
esac

export NAME="proven-ci-core_linux-$tree" REPO_ID=$GITHUB_REPOSITORY_ID WORKFLOW=$workflow
candidates=$(gh api -X GET "repos/$repo/actions/artifacts" -f name="$NAME" -f per_page=100 | jq -r '
  .artifacts[] | select(.name == $ENV.NAME and .expired == false
    and (.workflow_run.head_repository_id | tostring) == $ENV.REPO_ID)
  | "\(.workflow_run.id) \(.created_at)"') || none "the artifacts' list couldn't be read."

while read -r run made; do
  case $run in
  *[!0-9]* | '') continue ;;
  esac
  [ -n "$made" ] || continue
  export MADE=$made
  event=$(gh api "repos/$repo/actions/runs/$run" | jq -r '
    select((.workflow_id | tostring) == $ENV.WORKFLOW and .path == ".github/workflows/pr.yml"
    and (.head_repository.id | tostring) == $ENV.REPO_ID
    and (.event == "pull_request" or .event == "merge_group" or .event == "push" or .event == "workflow_dispatch")) | .event') || continue
  [ -n "$event" ] || continue
  export EVENT=$event
  job=$(gh api --paginate "repos/$repo/actions/runs/$run/jobs?filter=all&per_page=100" | jq -r '
    .jobs[] | select(.name == "Core on Linux" and .conclusion == "success"
      and .started_at != null and .completed_at != null
      and .started_at <= $ENV.MADE and $ENV.MADE <= .completed_at
      and all((.steps // [])[]; .conclusion == "success" or .conclusion == "skipped")
      and any((.steps // [])[]; .name == "Run ./.github/actions/tree-proof" and .conclusion == "success")
      and (any((.steps // [])[]; .name == "Compile the full core" and .conclusion == "success")
        or ($ENV.EVENT != "pull_request"
          and any((.steps // [])[]; .name == "Check against the pack" and .conclusion == "success"))))
    | .id | numbers') || continue
  if [ -n "$job" ]; then
    say "Core on Linux is skipped: its job passed in full on this tree, ${tree:0:12}, in" \
      "${GITHUB_SERVER_URL:-https://github.com}/$repo/actions/runs/$run."
    echo "$run"
    exit 0
  fi
done <<< "$candidates"
none "no run of this workflow has passed it in full on this tree, ${tree:0:12}."
