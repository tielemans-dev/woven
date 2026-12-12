#!/bin/bash
# Checks linux-legs.sh and runs-linux.tsv against nightly.yml's lists: no run lost or dealt twice,
# each leg in check.sh's order, the same jobs as before, the explicit selections, and a better
# balance than dealing in turn.
set -euo pipefail

here=$(cd "$(dirname "$0")/../.." && pwd)
yml=$here/.github/workflows/nightly.yml
legs=$here/.github/scripts/linux-legs.sh
times=$here/.github/scripts/runs-linux.tsv
list() { awk -v key="$1" '$0 == "  " key ": >-" { on = 1; next } on && !/^    / { exit } on' "$yml" | tr '\n' ' '; }
LINUX_RUNS=$(list LINUX_RUNS)
WAYLAND_RUNS=$(list WAYLAND_RUNS)
LINUX_SKIPS=$(awk '/^  LINUX_SKIPS: \|$/ { on = 1; next } on && !/^    / { exit } on { sub(/^    /, ""); print }' "$yml")
ALL=$(sh "$here/app/check.sh" --runs)
export LINUX_RUNS WAYLAND_RUNS LINUX_SKIPS ALL

status=0
check() {
  if [ "$2" = "$3" ]; then
    echo "ok: $1"
  else
    echo "FAIL: $1: wanted '$3', got '$2'"
    status=1
  fi
}
deal() { env RUNS="$1" SESSION="$2" EVENT="$3" "$legs"; }
runs_in() { echo "$1" | jq -r --arg s "$2" '.[] | select(.session == $s) | .runs' | tr '\n' ' '; }
shape() { echo "$1" | jq -r '.[] | "\(.session) \(.shard)/\(.of)"' | tr '\n' ',' ; }
sorted() { tr ' ' '\n' | grep . | sort; }

[ -s "$times" ] || { echo "FAIL: no $times"; exit 1; }

# The nightly: same legs and job counts as when it dealt in turn.
night=$(deal '' xvfb schedule)
check "the nightly's legs" "$(shape "$night")" \
  "xvfb 1/3,xvfb 2/3,xvfb 3/3,wayland 1/2,wayland 2/2,mutter 1/1,ime 1/1,"
# As it was before the times, the nightly's adblock-native is on every session but Wayland, mutter's too.
check "mutter runs relaunch" "$(runs_in "$night" mutter | sed 's/ $//')" "relaunch adblock-native"
check "ime is dealt no runs" "$(echo "$night" | jq -r '.[] | select(.session == "ime") | .runs')" ""

# Every run each session passes, once: skips out, the nightly's adblock-native on X11 and shots on Wayland in.
for pair in "xvfb:$LINUX_RUNS adblock-native" "wayland:$WAYLAND_RUNS shots"; do
  session=${pair%%:*}
  want=
  for run in $ALL; do
    case " ${pair#*:} " in *" $run "*) ;; *) continue ;; esac
    ! printf '%s\n' "$LINUX_SKIPS" | grep -q "^$run: " || continue
    want="$want $run"
  done
  dealt=$(runs_in "$night" "$session")
  check "$session's runs are each dealt once" "$(echo "$dealt" | sorted)" "$(echo "$want" | sorted)"
  check "$session's skips aren't dealt" "$(echo "$dealt" | sorted | grep -cE '^(keychain|scripting|filled|sidebar-right|overlays)$' || true)" 0
done
check "a night with no schedule leaves out adblock-native and shots" \
  "$(runs_in "$(deal '' xvfb push)" xvfb | tr ' ' '\n' | grep -cx adblock-native || true)$(runs_in "$(deal '' xvfb push)" wayland | tr ' ' '\n' | grep -cx shots || true)" 00

# Each leg runs in check.sh's order.
ordered=ok
while read -r leg; do
  mine=$(echo "$leg" | jq -r .runs)
  want=
  for run in $ALL; do
    case " $mine " in *" $run "*) want="$want $run" ;; esac
  done
  [ "${want# }" = "$mine" ] || ordered="out of order: $mine"
done < <(echo "$night" | jq -c '.[]')
check "each leg is in check.sh's order" "$ordered" ok

# The balance: the slowest xvfb and wayland leg by runs-linux.tsv, against dealing in turn.
slowest() {
  echo "$1" | jq -r --arg s "$2" '.[] | select(.session == $s) | .runs' | while read -r mine; do
    total=0
    for run in $mine; do
      secs=$(awk -F'\t' -v s="$2" -v r="$run" '$1 == s && $2 == r { print $3 }' "$times")
      total=$((total + ${secs:-60}))
    done
    echo "$total"
  done | sort -n | tail -1
}
in_turn() {
  of=$2 i=0
  want=$(echo "$1" | jq -r --arg s "$3" '.[] | select(.session == $s) | .runs' | tr '\n' ' ' | sorted)
  worst=0
  for shard in $(seq "$of"); do
    total=0 i=0
    for run in $ALL; do
      echo "$want" | grep -qx -- "$run" || continue
      if [ $((i % of + 1)) = "$shard" ]; then
        secs=$(awk -F'\t' -v s="$3" -v r="$run" '$1 == s && $2 == r { print $3 }' "$times")
        total=$((total + ${secs:-60}))
      fi
      i=$((i + 1))
    done
    [ "$total" -le "$worst" ] || worst=$total
  done
  echo "$worst"
}
for pair in xvfb:3 wayland:2; do
  session=${pair%%:*}
  now=$(slowest "$night" "$session")
  was=$(in_turn "$night" "${pair#*:}" "$session")
  if [ "$now" -lt "$was" ]; then
    echo "ok: $session's slowest leg is $now s by runs-linux.tsv, from $was s dealt in turn"
  else
    echo "FAIL: $session's slowest leg is $now s, no better than $was s dealt in turn"
    status=1
  fi
done

# Dealt by time: the long run has a leg to itself, a run with no time counts for 60 s.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf 'xvfb\tload\t1000\nxvfb\tkeys\t10\nxvfb\ttabs\t10\nxvfb\thistory\t10\n' > "$tmp/times.tsv"
fake() { ALL=$1 LINUX_RUNS=$1 RUN_TIMES=$2 RUNS='' SESSION=xvfb EVENT='' "$legs" | jq -r '[.[:3][] | .runs] | join("|")'; }
check "the long run is alone, the rest share the others" "$(fake 'load keys tabs history' "$tmp/times.tsv")" "load|keys history|tabs"
check "no times, no run stands out" "$(fake 'a b c' /dev/null)" "a|b|c"

# Asked for by name: one leg, in check.sh's order; all keeps the jobs; ime and drops add the ime leg.
named=$(deal 'tabs load window' xvfb push)
check "named runs go in one xvfb leg, in order" "$(shape "$named")" "xvfb 1/1,"
in_order() {
  for run in $ALL; do
    case " $1 " in *" $run "*) printf '%s ' "$run" ;; esac
  done | sed 's/ $//'
}
check "named runs keep check.sh's order" "$(runs_in "$named" xvfb | sed 's/ $//')" "$(in_order 'tabs load window')"
check "named runs without ime or drops have no ime leg" "$(echo "$named" | jq -r '[.[] | .session] | join(",")')" xvfb
check "named drops adds the ime leg" "$(shape "$(deal 'drops' xvfb push)")" "xvfb 1/1,ime 1/1,"
check "runs=all over wayland alone" "$(shape "$(deal all wayland push)")" "wayland 1/2,wayland 2/2,ime 1/1,"
check "mutter alone, named" "$(shape "$(deal 'relaunch' mutter push)")" "mutter 1/1,"
check "sway named" "$(shape "$(deal 'tabs' sway push)")" "sway 1/1,"
all_x=$(deal all xvfb push)
check "all dealt over 3 xvfb jobs, each run once" "$(runs_in "$all_x" xvfb | sorted | tr '\n' ' ')" \
  "$(for run in $ALL; do printf '%s\n' "$LINUX_SKIPS" | grep -q "^$run: " || echo "$run"; done | sort | tr '\n' ' ')"

exit $status
