#!/bin/bash
# Drives woven's real Woven 2.0 journeys on a private HiDPI stage display, in dark and light,
# over seeded light and dark pages, and leaves resized captures and state lines to inspect.
# Usage: tools/ui-smoke.sh [--rune]   (WOVEN_APP=<Browser.app>, UI_SMOKE_OUT=<dir> to override)
set -eu

tools=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$tools")
app=${WOVEN_APP:-$root/app/build/Browser.app}
browser=$app/Contents/MacOS/Browser
out=${UI_SMOKE_OUT:-$HOME/.cache/woven-ui-smoke/$(date +%Y%m%d-%H%M%S)}
profile=$HOME/Library/Caches/woven-ui-smoke
if [ "${1:-}" = --rune ]; then
  app=$root/app/build/Rune.app
  browser=$app/Contents/MacOS/Browser
  profile=
fi
log=$out/browser.log
step=0
since=0
failed=
rune_profile=
stage_pid=
fixture_pid=
pid=

[ "$(uname)" = Darwin ] || { echo "ui-smoke: the stage display is the Mac's; on Linux use tools/headless.sh" >&2; exit 2; }
[ -x "$browser" ] || { echo "ui-smoke: no $browser; build it with app/build.sh" >&2; exit 2; }
if pgrep -f "^$app/" > /dev/null; then
  echo "ui-smoke: $app is already running; quit it first" >&2
  exit 2
fi

now_ms() { perl -MTime::HiRes=time -e 'printf "%d\n", time() * 1000'; }
started=$(now_ms)
timings=

timed() {
  timings="$timings$1 $(($(now_ms) - $2)) ms
"
}

say() { printf 'ui-smoke: %s\n' "$*"; }

fail() {
  failed=1
  echo "FAIL: $*" >&2
  if [ -f "$log" ]; then
    echo "--- last lines of $log" >&2
    tail -25 "$log" >&2
  fi
  exit 1
}

cleanup() {
  status=$?
  exec 3>&- 2> /dev/null || true
  if [ -n "$pid" ] && kill -0 "$pid" 2> /dev/null; then
    kill -TERM "$pid" 2> /dev/null || true
    for _ in $(seq 50); do kill -0 "$pid" 2> /dev/null || break; sleep 0.1; done
    kill -KILL "$pid" 2> /dev/null || true
  fi
  for _ in $(seq 50); do pgrep -f "^$app/" > /dev/null || break; sleep 0.1; done
  pkill -KILL -f "^$app/" 2> /dev/null || true
  [ -z "$fixture_pid" ] || kill "$fixture_pid" 2> /dev/null || true
  exec 7>&- 2> /dev/null || true
  [ -z "$stage_pid" ] || { sleep 0.2; kill "$stage_pid" 2> /dev/null || true; }
  rm -f "$out/drive" "$out/stage-in"
  if [ -n "${rune_profile:-}" ]; then rm -rf "$rune_profile"; fi
  if pgrep -f "^$app/" > /dev/null; then
    echo "ui-smoke: woven processes outlived the run: $(pgrep -f "^$app/" | tr '\n' ' ')" >&2
    status=1
  fi
  [ "$status" = 0 ] || [ -n "$failed" ] || echo "FAIL: ui-smoke stopped at a failed command (status $status)" >&2
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

mkdir -p "$out"
if [ -z "$profile" ]; then
  rune_profile=$(mktemp -d "$HOME/Library/Caches/woven-rune-XXXXXX")
  profile=$rune_profile
else
  rm -rf "$profile"
fi
mkdir -p "$profile/Default"

# shellcheck source=tools/swift-cached.sh
. "$tools/swift-cached.sh"
swift_tool "$tools/stage-display.swift" || fail "the stage display tool didn't compile"
mkfifo "$out/stage-in"
"${swift_tool_path:?}" < "$out/stage-in" > "$out/stage.out" 2> "$out/stage.log" &
stage_pid=$!
exec 7> "$out/stage-in"
for _ in $(seq 100); do grep -q '^STAGE_DISPLAY_ID=' "$out/stage.out" && break; sleep 0.1; done
stage=$(sed -n 's/^STAGE_DISPLAY_ID=//p' "$out/stage.out")
[ -n "$stage" ] || fail "the stage display didn't come up: $(cat "$out/stage.log")"
say "stage display $stage: $(sed -n 's/^stage-display: //p' "$out/stage.log")"

python3 -I "$tools/ui-fixtures/server.py" > "$out/fixtures.out" 2> "$out/fixtures.log" &
fixture_pid=$!
for _ in $(seq 50); do grep -q '^FIXTURE_PORT=' "$out/fixtures.out" && break; sleep 0.1; done
port=$(sed -n 's/^FIXTURE_PORT=//p' "$out/fixtures.out")
[ -n "$port" ] || fail "the fixture server didn't say its port"
light_url=http://light.localhost:$port/light
dark_url=http://dark.localhost:$port/dark

mkfifo "$out/drive"
launched=$(now_ms)
(
  unset BROWSER_DISPLAY
  export HEADLESS_STAGE_DISPLAY="$stage" BROWSER_DRIVE=1 BROWSER_PROFILE_DIR="$profile"
  export BROWSER_ONBOARDING=skip BROWSER_STACK_TRACES=off
  exec "$browser"
) < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"

mark() { since=$(wc -l < "$log"); }

await() {
  local _
  for _ in $(seq "${3:-150}"); do
    tail -n +"$((since + 1))" "$log" | grep -q "$1" && return 0
    kill -0 "$pid" 2> /dev/null || fail "woven exited while waiting for: $2"
    sleep 0.1
  done
  fail "$2"
}

send() {
  local kept=$since
  step=$((step + 1))
  since=0
  echo "$*" >&3
  await "^browser: drive $step done" "the driver didn't finish \"$*\"" 300
  since=$kept
  ! grep -q "^browser: drive $step: can't do that" "$log" ||
    fail "the driver couldn't do \"$*\": $(grep -E "^browser: (clickid|rightclickid|hoverid|probe|ui2 run) " "$log" | tail -1)"
}

state() {
  send state
  grep '^browser: ui2 state ' "$log" | tail -1 | sed 's/^browser: ui2 state //' > "$out/state.json"
  cp "$out/state.json" "$out/state-$step.json"
}

field() {
  python3 -I -c '
import json, sys
value = json.load(open(sys.argv[1]))
for key in sys.argv[2].split("."):
    value = value[int(key)] if isinstance(value, list) else value[key]
print(value if isinstance(value, str) else json.dumps(value))
' "$out/state.json" "$1"
}

expect_state() {
  local _
  for _ in $(seq 30); do
    [ "$(field "$1")" = "$2" ] && return 0
    sleep 0.1
    state
  done
  fail "$3: state $1 is $(field "$1"), not $2 ($(cat "$out/state.json"))"
}

elements() {
  local from
  from=$(wc -l < "$log")
  send elements
  tail -n +"$((from + 1))" "$log" | grep '^browser: element ' > "$out/elements-$step.txt" || true
  cp "$out/elements-$step.txt" "$out/elements.txt"
}

painted() {
  grep -q "^browser: element $1 $2 " "$out/elements.txt"
}

until_painted() {
  for _ in $(seq 30); do
    elements
    painted "$1" "$2" && return 0
    sleep 0.1
  done
  return 1
}

capture() {
  local name=$1
  shift
  sleep 0.4
  "$tools/window-screenshot.sh" "$pid" "$out/$name@2x.png" "$@" ||
    fail "the capture $name didn't save"
  sips -Z 1000 "$out/$name@2x.png" --out "$out/$name.png" > /dev/null
  say "captured $out/$name.png"
}

open_page() {
  local before
  before=$(now_ms)
  mark
  send run New Tab
  await '^browser: ui2 field shown ' "New Tab didn't show One Field"
  send type "$1"
  send key return
  await "^browser: loaded [0-9]* $1\$" "$1 didn't load"
  timed "load $1" "$before"
  opened_tab=$(grep "^browser: loaded [0-9]* $1\$" "$log" | tail -1 | cut -d' ' -f3)
}

await '^browser: ui2 shell opened' "Woven 2.0's shell didn't open"
timed "launch to shell" "$launched"

if [ "${1:-}" = --rune ]; then
  . "$root/app/platform/mac/rune/smoke.sh"
  exit 0
fi

for theme in dark light; do
  say "journey 1, Empty Space at rest, $theme"
  before=$(now_ms)
  send theme "$theme"
  timed "theme $theme" "$before"
  state
  expect_state appearance "$theme" "theme $theme didn't take"
  expect_state empty_field_hidden false "the Empty Space bar isn't at rest"
  [ "$(field tabs)" = "[]" ] || fail "a fresh profile shows tabs: $(field tabs)"
  until_painted browser empty-field || fail "the Empty Space bar wasn't painted"
  capture "empty-$theme" all
  before=$(now_ms)
  mark
  send clickid empty-field
  await '^browser: ui2 field shown EmptySpace$' "clicking the Empty Space bar didn't open One Field"
  timed "empty bar click to field" "$before"
  state
  expect_state modal field "the Empty Space bar opened no field"
  expect_state empty_field_hidden true "the open field left the Empty Space bar behind it"
  send key escape
  state
  expect_state modal none "escape didn't dismiss One Field"
  expect_state empty_field_hidden false "dismissing One Field didn't bring the Empty Space bar back"
  until_painted browser empty-field || fail "the Empty Space bar didn't come back"
done

say "journey 2, seeded light and dark pages"
open_page "$light_url"
light_tab=$opened_tab
open_page "$dark_url"
dark_tab=$opened_tab
for _ in $(seq 30); do
  state
  [ "$(field favicons_loaded)" -ge 2 ] && break
  sleep 0.2
done
[ "$(field favicons_loaded)" -ge 2 ] || fail "the pages' favicons didn't load: $(cat "$out/state.json")"
listed() {
  python3 -I -c 'import json, sys; sys.exit(int(sys.argv[3]) not in json.load(open(sys.argv[1]))[sys.argv[2]])' \
    "$out/state.json" "$1" "$2"
}

settles() {
  for _ in $(seq 30); do
    state
    listed "$1" "$2" && return 0
    sleep 0.1
  done
  return 1
}

send run Favorite Tab
settles favorites "$dark_tab" || fail "Favorite Tab didn't make tab $dark_tab a Favorite"
[ "$(field rail_mode)" != hidden ] || send run Toggle Sidebar
until_painted rail "woven-favorite-$dark_tab" || fail "the favorite dark tab isn't in the sidebar"
send rightclickid "woven-favorite-$dark_tab"
until_painted "[^ ]*" "woven-menu-0" || fail "right-clicking the favorite tile didn't open its menu"
send menukeytransfer
send hoverid woven-menu-0
until_painted menu woven-menu-0 || fail "moving the keyboard to the menu dismissed it"
send clickid "woven-menu-0"
for _ in $(seq 30); do
  state
  ! listed favorites "$dark_tab" && break
  sleep 0.1
done
! listed favorites "$dark_tab" || fail "Remove from Favorites didn't remove tab $dark_tab"
python3 -I -c '
import json, sys
tab = next(t for t in json.load(open(sys.argv[1]))["tabs"] if t["id"] == int(sys.argv[2]))
assert tab["title"] == "Dark Fixture" and tab["favicon"], tab
' "$out/state.json" "$dark_tab" || fail "removing a Favorite lost its page title or favicon"
[ "$(field rail_mode)" != hidden ] || send run Toggle Sidebar
until_painted rail "[^ ]*-$dark_tab" || fail "removing tab $dark_tab from Favorites dropped it from the sidebar"
send run Favorite Tab
settles favorites "$dark_tab" || fail "re-favoriting tab $dark_tab didn't restore it as a Favorite"
[ "$(field rail_mode)" != hidden ] || send run Toggle Sidebar
until_painted rail "[^ ]*-$light_tab" || fail "the light tab isn't in the sidebar to select"
rail_id=$(grep -o "^browser: element rail [^ ]*-$light_tab " "$out/elements.txt" | head -1 | cut -d' ' -f4)
[ -n "$rail_id" ] || fail "the light tab isn't in the sidebar to select"
send clickid "$rail_id"
state
expect_state selected "$light_tab" "the light tab didn't take the selection"
send run Pin Tab
settles pinned "$light_tab" || fail "Pin Tab didn't pin tab $light_tab"
[ "$(field rail_mode)" != hidden ] || send run Toggle Sidebar
until_painted rail "[^ ]*-$light_tab" || fail "the pinned light tab left the sidebar"
! painted browser empty-field || fail "the Empty Space bar is still listed once the Space has tabs"
grep -q "^browser: element rail [^ ]*-$light_tab " "$out/elements.txt" ||
  fail "the pinned light tab left the sidebar"
grep -q "^browser: element rail [^ ]*-$dark_tab " "$out/elements.txt" ||
  fail "the favorite dark tab left the sidebar"
state
capture sidebar-pinned all

say "Ctrl+Tab from the page and the sidebar"
for origin in page sidebar; do
  if [ "$origin" = page ]; then
    send click 690 360
  else
    send click 115 24
  fi
  mark
  send key tab ctrl
  await '^browser: tab switcher shown$' "Ctrl+Tab didn't show a preview from the $origin" 50
  mark
  send key escape ctrl
  send flags
  await '^browser: tab switcher hidden$' "Escape left the preview open from the $origin" 50
  state
  expect_state selected "$light_tab" "Escape didn't return to the original tab from the $origin"
done

say "journey 3, One Field Ask over /light, then Connect a provider"
for theme in dark light; do
  send theme "$theme"
  state
  expect_state selected "$light_tab" "the light page isn't shown"
  before=$(now_ms)
  mark
  send run New Tab
  await '^browser: ui2 field shown ' "New Tab didn't show One Field"
  send clickid field-mode-ask
  timed "field to Ask ($theme)" "$before"
  state
  expect_state field_mode ask "the Ask segment didn't switch One Field"
  until_painted modal composer-connect || fail "One Field's Ask composer has no Connect a provider pill"
  capture "ask-$theme"
  before=$(now_ms)
  mark
  send clickid composer-connect
  await '^browser: ui2 settings opened' "Connect a provider didn't open Settings" 100
  for _ in $(seq 20); do
    state
    [ "$(field key_window)" = settings ] && break
    sleep 0.1
  done
  timed "connect to Settings ($theme)" "$before"
  expect_state settings_room Models "Settings didn't open on Models"
  expect_state key_window settings "Settings isn't the key window"
  capture "settings-providers-$theme" all
  send key escape
  for _ in $(seq 20); do
    state
    [ "$(field settings_room)" = null ] && break
    sleep 0.1
  done
  expect_state settings_room null "escape didn't close Settings"
  [ "$(field modal)" = none ] || send key escape
done

say "journey 4, new-tab focus and saved addresses"
send key t cmd
until_painted modal field-bar || fail "the new-tab page didn't open"
send type unsent
send click 900 640
send click 115 24
state
expect_state modal field "a blank click dismissed the new-tab page"
expect_state selected "$light_tab" "a blank click changed tabs"
send key w cmd
state
expect_state modal none "close didn't dismiss the new-tab page"
expect_state selected "$light_tab" "close got through to the underlying tab"

for kind in pin favorite; do
  original="http://$kind.localhost:$port/saved?query=1#start"
  send key t cmd
  until_painted modal field-bar || fail "the field didn't open from the sidebar"
  send type replace
  send click 115 24
  if [ "$kind" = pin ]; then
    send key l cmd
  else
    send clickid toolbar-address
  fi
  mark
  send type "$original"
  send key return
  await "^browser: loaded [0-9]* $original\$" "address editing on the new-tab page failed"
  state
  saved=$(field selected)
  [ "$saved" != "$light_tab" ] || fail "editing the new-tab field replaced an open tab"
  if [ "$kind" = pin ]; then
    send run Pin Tab
    id=woven-sheet-tab-$saved
  else
    send run Favorite Tab
    id=woven-favorite-$saved
  fi
  until_painted rail "$id" || fail "the $kind is missing"
  mark
  send click 620 310
  away="http://$kind.localhost:$port/dark"
  await "^browser: loaded $saved $away\$" "the link didn't load inside the $kind"
  mark
  send clickid "$id"
  await "^browser: loaded $saved $original\$" "the $kind didn't restore its saved address"
  mark
  send key z cmd
  await "^browser: loaded $saved $away\$" "undo didn't restore the visited page"
  send clickid "$rail_id"
  state
  expect_state selected "$light_tab" "the original light page was lost"
  mark
  send clickid "$id"
  await "^browser: loaded $saved $original\$" "the background $kind didn't restore its address"
  send clickid "$rail_id"
  state
  expect_state selected "$light_tab" "the original tab was replaced"
done

say "journey 5, profile history and archive"
send key y cmd
until_painted modal journal-entry-0 || fail "history didn't list a visit"
send clickid journal-remove-0
until_painted modal journal-confirm || fail "history didn't ask before removing a visit"
send key escape
until_painted modal journal-entry-0 || fail "cancelling removal dismissed history"
send clickid journal-archive
until_painted modal journal-query || fail "the archive didn't open"
send key escape
state
expect_state modal none "archive didn't close"
expect_state selected "$light_tab" "inspecting history changed the page"
open_page "http://archive.localhost:$port/dark"
mark
send key w cmd
await '^browser: archive [1-9]' "closing a page didn't send it to the archive"
send run View Archive
until_painted modal journal-entry-0 || fail "the archive didn't list a closed page"
send clickid journal-entry-0
state
expect_state modal none "restoring a page didn't close the archive"
for _ in $(seq 30); do
  state
  [ "$(field selected)" != "$light_tab" ] && break
  sleep 0.1
done
python3 -I -c '
import json, sys
s = json.load(open(sys.argv[1]))
assert any(t["id"] == s["selected"] and t["url"] == sys.argv[2] for t in s["tabs"])
' "$out/state.json" "http://archive.localhost:$port/dark" || fail "the archived page wasn't restored"

say "hot paths"
printf '%s' "$timings" | sed 's/^/  /'
grep -E '^browser: (launch window at|first frame|UI shown at|selected [0-9]+ in|ui2 field shown)' "$log" | sort | uniq -c | sed 's/^/  /' || true
say "total $(($(now_ms) - started)) ms; captures, state and elements in $out"
say "passed"
