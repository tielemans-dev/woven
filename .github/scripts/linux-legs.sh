#!/bin/bash
# The Linux check's legs, as the JSON array nightly.yml's linux-shards job takes for its matrix:
# one per session and shard, {session, shard, of, runs}, then the ime leg when the check has it.
#
# A session's runs are dealt over its jobs (3 for xvfb, 2 for wayland, 1 for the rest) by the
# seconds in runs-linux.tsv, the longest first into the job with the least so far, instead of in
# turn, so no job waits on the others. Each job runs its share in check.sh's order. Runs asked for
# by name go in one job. tools/linux-run-times.py makes runs-linux.tsv.
#
# In env: RUNS, SESSION, EVENT as the gate has them, LINUX_RUNS, WAYLAND_RUNS and LINUX_SKIPS from
# nightly.yml; ALL (check.sh's runs) and RUN_TIMES (the file of times) when not the repo's own.
set -euo pipefail
here=$(dirname "$0")
all=${ALL:-$(sh "$here/../../app/check.sh" --runs)}
times=${RUN_TIMES:-$here/runs-linux.tsv}
RUNS=${RUNS:-} SESSION=${SESSION:-xvfb} EVENT=${EVENT:-}
case $SESSION in
wayland | mutter) sessions=$SESSION ;;
*) sessions=$SESSION; [ -n "$RUNS" ] || sessions="$SESSION wayland mutter" ;;
esac
legs=
for session in $sessions; do
  passing=$LINUX_RUNS
  [ "$session" != wayland ] || passing=$WAYLAND_RUNS
  [ "$session" != mutter ] || passing=relaunch
  if [ "$EVENT" = schedule ]; then
    [ "$session" = wayland ] || passing="$passing adblock-native"
    [ "$session" != wayland ] || passing="$passing shots"
  fi
  case $RUNS in
  '') runs=$passing ;;
  all) runs=$all ;;
  *) runs=$RUNS ;;
  esac
  todo=
  for run in $all; do
    case " $runs " in *" $run "*) ;; *) continue ;; esac
    ! printf '%s\n' "${LINUX_SKIPS:-}" | grep -q "^$run: " || continue
    todo="$todo $run"
  done
  of=1
  case $RUNS in ''|all) of=3; [ "$session" != wayland ] || of=2; [ "$session" != mutter ] || of=1 ;; esac
  # Each run of todo, in order, with the job it goes to.
  dealt=$(for run in $todo; do echo "$run"; done | awk -v of="$of" -v session="$session" -v file="$times" '
    FILENAME == file { if ($0 !~ /^#/ && NF == 3 && $1 == session) t[$2] = $3; next }
    { run[++n] = $1; secs[n] = ($1 in t) ? t[$1] : 60 }
    END {
      for (i = 1; i <= n; i++) order[i] = i
      for (a = 2; a <= n; a++) {
        x = order[a]
        for (b = a - 1; b >= 1 && secs[order[b]] < secs[x]; b--) order[b + 1] = order[b]
        order[b + 1] = x
      }
      for (j = 1; j <= of; j++) load[j] = 0
      for (a = 1; a <= n; a++) {
        best = 1
        for (j = 2; j <= of; j++) if (load[j] < load[best]) best = j
        job[order[a]] = best
        load[best] += secs[order[a]]
      }
      for (i = 1; i <= n; i++) print run[i], job[i]
    }' FS='[ \t]+' "$times" FS=' ' -)
  for shard in $(seq "$of"); do
    mine=$(printf '%s\n' "$dealt" | awk -v n="$shard" 'NF && $2 == n { printf "%s ", $1 }')
    legs="$legs$(jq -cn --arg session "$session" --argjson shard "$shard" --argjson of "$of" \
      --arg runs "${mine% }" '{$session, $shard, $of, $runs}'),"
  done
done
case $RUNS in ''|all|*drops*|*ime*) legs="$legs"'{"session":"ime","shard":1,"of":1,"runs":""},' ;; esac
echo "[${legs%,}]"
