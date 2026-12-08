# check.sh runs this at 695, only when named.

log="$out/board-perf.log"
cdp_log="$out/board-perf-cdp.log"
dir="$out/board-perf"
rm -rf "$dir"
mkdir -p "$dir"
step=0
rm -f "$saved" "$launch_frame"

board_stamp() {
  if [ -n "${EPOCHREALTIME:-}" ]; then
    stamp=$EPOCHREALTIME
    stamp_us=${stamp#*[.,]}
    stamp="${stamp%[.,]*}${stamp_us%???}"
  else
    stamp=$(python3 -I -c 'import time; print(int(time.time() * 1000))')
  fi
}
board_index() {
  echo $(pinned) $(today) | tr ' ' '\n' | grep -nx "$1" | cut -d: -f1
}
board_open() {
  before=$(today)
  send key t cmd
  bar_shown "⌘T didn't open the command bar for $2"
  send insert "$1"
  send key return
  expect "^browser: today [0-9][0-9]* $before\$" "$2 didn't open at the top of Today"
  tab=$(today | cut -d' ' -f1)
  expect "^browser: loaded $tab " "$2 didn't load in its tab"
}
board_traced() {
  local trace_categories=$1 trace_file=$dir/$2
  shift 2
  since=$(wc -l < "$cdp_log")
  echo "trace start $trace_categories" >&5
  board_cdp_await "$since" '^cdp: tracing$' "DevTools didn't start tracing"
  "$@"
  since=$(wc -l < "$cdp_log")
  echo "trace end $trace_file" >&5
  board_cdp_await "$since" "^cdp: traced $trace_file" "DevTools didn't write $trace_file"
  ! tail -n +$((since + 1)) "$cdp_log" | grep -q "^cdp: traced .* lossy$" ||
    echo "board-perf: $2: the browser dropped some of the trace"
}
board_cdp_await() {
  for _ in $(seq 600); do
    tail -n +$(($1 + 1)) "$cdp_log" | grep -q "$2" && return 0
    kill -0 "$pid" 2> /dev/null || fail "the browser exited, waiting for: $3"
    sleep 0.1
  done
  fail "$3: $(tail -3 "$cdp_log" | tr '\n' ' ')"
}
board_switch() {
  switch "$(board_index "$1") cmd" "$1"
  since=$(wc -l < "$cdp_log")
  echo "frame $2" >&5
  board_cdp_await "$since" '^cdp: frame ' "tab $1's page didn't say it drew"
  tail -n +$((since + 1)) "$cdp_log" | grep -q '^cdp: frame visible$' ||
    fail "tab $1's page drew hidden: $(tail -n +$((since + 1)) "$cdp_log" | grep '^cdp: frame ')"
}
board_switches() {
  for _ in $(seq "$1"); do
    board_switch "$4" "$5"
    board_switch "$2" "$3"
  done
}
board_memory() {
  python3 -I check/usage.py snap "$procs" "$dir/memory-$1.json" kinds || fail "the browser's usage didn't read"
  echo "board-perf: memory, $1: $(python3 -I check/usage.py memory "$dir/memory-$1.json") MiB processes" \
    "($(python3 -I check/usage.py kinds "$dir/memory-$1.json" | tr '\n' ' ' | sed 's/ $//'))"
}
board_stats() {
  sort -n | awk '{ v[NR] = $1 } END {
    if (!NR) { print "none"; exit }
    m = NR % 2 ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2
    printf "median %.1f, largest %.1f, n=%d", m, v[NR], NR }'
}
board_spans() {
  python3 -I check/board_trace.py switches "$dir/$1" > "$dir/$1.spans" ||
    fail "the switch trace $1 didn't read"
  incomplete=$(grep -c '^incomplete$' "$dir/$1.spans" || true)
  grep -v '^incomplete$' "$dir/$1.spans" > "$dir/$1.ms" || true
  [ -s "$dir/$1.ms" ] || fail "the trace $1 has no switch span: $(tr '\n' ' ' < "$dir/$1.spans")"
  if [ -n "${3:-}" ]; then
    echo "board-perf: tab switch, $3, Chrome's span: $(awk 'NR % 2 == 1' "$dir/$1.spans" |
      grep -v incomplete | board_stats) ms; gate 16 ms; on $on_cpu"
    echo "board-perf: tab switch, $4, Chrome's span: $(awk 'NR % 2 == 0' "$dir/$1.spans" |
      grep -v incomplete | board_stats) ms; gate 16 ms; on $on_cpu"
  else
    echo "board-perf: tab switch, $2, Chrome's span: $(board_stats < "$dir/$1.ms") ms; gate 16 ms; on $on_cpu"
  fi
  [ "$incomplete" = 0 ] || echo "board-perf: $1: $incomplete of the switches were cut off before their frame"
  over=$(awk '$1 > 16' "$dir/$1.ms" | wc -l | tr -d ' ')
  [ "$over" = 0 ] || echo "board-perf: FINDING: $over of $1's switches took over 16 ms on $on_cpu: $(tr '\n' ' ' < "$dir/$1.ms")"
}
board_png() {
  python3 -I - "$1" "$2" << 'PYEOF' || fail "the $2 by $2 picture wasn't written"
import os, struct, sys, zlib
side = int(sys.argv[2])
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
row = side * 4 + 1
pixels = bytearray(os.urandom(side * row))
pixels[::row] = bytes(side)  # each row's filter byte: none
with open(sys.argv[1], "wb") as f:
    f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", side, side, 8, 6, 0, 0, 0)) +
            chunk(b"IDAT", zlib.compress(bytes(pixels), 0)) + chunk(b"IEND", b""))
PYEOF
}
board_add() {
  send dragover 580 380 file "$(app_path "$1")"
  send dragover $page_point
  expect '^browser: drag over [A-Za-z]* taken$' "the Board's page didn't take the $3 picture dragged over it"
  board_stamp
  dropped=$stamp
  send dragdrop $page_point
  dropped_step=$step
  expect '^browser: drag dropped$' "the Board's page didn't take the $3 picture let go over it"
  for _ in $(seq 1200); do
    [ "$(since "$dropped_step" | grep -c 'browser: board added ')" -ge "$4" ] && break
    since "$dropped_step" | grep -q 'browser: board refused a write$' &&
      fail "the Board refused the $3 picture's write"
    kill -0 "$pid" 2> /dev/null || fail "the browser exited adding the $3 picture"
    sleep 0.1
  done
  [ "$(since "$dropped_step" | grep -c 'browser: board added ')" -ge "$4" ] ||
    fail "the $3 picture's add didn't finish in 2 minutes: $(since "$dropped_step" | grep 'browser: board ' | tr '\n' ' ')"
  expect 'browser: board saved$' "the Board wasn't saved after the $3 picture was added" "$dropped_step"
  since "$dropped_step" > "$dir/add-$3-$2.log"
  python3 -I check/board_trace.py since "$dropped" "$dir/add-$3-$2.log" 'browser: board added ' \
    > "$dir/add-$3-$2" || fail "the $3 picture's add times didn't read"
}

id=$(printf 'c%.0s' $(seq 32))
mkdir -p "$profile_dir/Default/Boards/$id"
python3 -I - "$profile_dir/Default/Boards/$id/board.json" << 'PYEOF' || fail "the Board of 2,000 notes wasn't written"
import json, sys
words = "shelf sink tile grout oak brass hinge drawer lamp cord paint primer sample swatch quote".split()
cards = []
for i in range(2000):
    text = " ".join(words[(i + j) % len(words)] for j in range(300))[:1500]
    cards.append({"id": "n%04d" % i, "kind": "note", "x": 20 + 260 * (i % 50),
                  "y": 20 + 260 * (i // 50), "w": 240, "text": text})
board = {"version": 1, "camera": {"x": 0, "y": 0, "zoom": 1}, "cards": cards}
with open(sys.argv[1], "w", encoding="utf-8") as f:
    json.dump(board, f, separators=(",", ":"))
PYEOF
size=$(wc -c < "$profile_dir/Default/Boards/$id/board.json" | tr -d ' ')
[ "$size" -lt 4194304 ] || fail "the Board of 2,000 notes is $size bytes, over the 4 MiB a Board's file may hold"

scratch=$(mktemp -d)
plain_a_url='data:text/html,plain-a<title>plain-a</title>'
plain_b_url='data:text/html,plain-b<title>plain-b</title>'
: > "$log"
start_with_cdp "$plain_a_url" "$profile_dir" ""
await_load
send click $page_point
plain_a=$(today | cut -d' ' -f1)
[ -n "$plain_a" ] || fail "the first page's tab isn't in Today"
board_open "$plain_b_url" "the second plain page"
plain_b=$tab
board_memory "two plain pages"

board_open "chrome://board/$id" "the Board of 2,000 notes"
board=$tab
expect "^browser: loaded $board chrome://board/$id\$" "the Board of 2,000 notes didn't load"
switch "$(board_index "$plain_a") cmd" "$plain_a"
expect 'browser: board saved$' "the Board of 2,000 notes didn't save as its tab hid"
switch "$(board_index "$board") cmd" "$board"
board_memory "two plain pages and the Board shown"
switch "$(board_index "$plain_a") cmd" "$plain_a"
expect 'browser: board saved$' "the Board of 2,000 notes didn't save as its tab hid again"
board_memory "two plain pages, the Board in the background"

on_cpu=$(runner_cpu)
board_traced latency switches-plain.json board_switches 10 "$plain_a" data:text/html,plain-a "$plain_b" data:text/html,plain-b
board_spans switches-plain.json "between two plain pages"
board_traced latency switches-board.json board_switches 10 "$plain_a" data:text/html,plain-a "$board" "chrome://board/$id"
board_spans switches-board.json "" "plain page to the Board" "the Board to a plain page"

switch "$(board_index "$board") cmd" "$board"
board_png "$scratch/small.png" 512
board_png "$scratch/big.png" 3600
echo "board-perf: pictures $(wc -c < "$scratch/small.png" | tr -d ' ') and $(wc -c < "$scratch/big.png" | tr -d ' ') bytes"
for kind in small big; do
  files=1
  [ "$kind" = small ] || files=2
  for n in 1 2 3; do
    board_traced toplevel "add-$kind-$n.json" board_add "$scratch/$kind.png" "$n" "$kind" "$files"
    python3 -I check/board_trace.py ui "$dir/add-$kind-$n.json" > "$dir/add-$kind-$n.ui" ||
      fail "the UI thread's tasks in add-$kind-$n.json didn't read"
    read -r longest from own own_from own_count own_sum < "$dir/add-$kind-$n.ui"
    echo "board-perf: add $kind $n: UI thread's longest task of the Board's $own ms (from $own_from;" \
      "$own_count tasks, $own_sum ms in all), of any $longest ms (from $from);" \
      "board added at $(tr '\n' ' ' < "$dir/add-$kind-$n" | sed 's/ $//' | sed 's/ / and /') ms from the drop"
  done
done
../tools/window-screenshot.sh "$pid" "$out/board-perf.png" || fail "no window to capture"
quit
exec 5>&-
rm -rf "$profile_dir" "$scratch"
echo "ok: the Board of 2,000 notes' tab switches, memory and picture adds are in the board-perf lines" \
  "above and in $dir. Window: $out/board-perf.png"
