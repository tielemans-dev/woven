# Sourced by tools/ui-smoke.sh --rune, using its private display, driver and fixtures.
rune_check() {
  mark
  send rune state
  await "^rune: $1" "$2" 5
}

idle_sample() {
  local usage=$root/app/check/usage.py before=$out/$1-before.json after=$out/$1-after.json
  sleep 2
  mark
  python3 -I "$usage" snap "$app/" "$before"
  sleep 10
  python3 -I "$usage" snap "$app/" "$after"
  if tail -n +"$((since + 1))" "$log" | grep -q '^rune: frame '; then
    fail "Rune requested frames while idle"
  fi
  say "$1 CPU % and wakeups/s $(python3 -I "$usage" idle "$before" "$after")"
  say "$1 footprint MiB and processes $(python3 -I "$usage" memory "$after")"
}

opens() {
  local i start count=${RUNE_OPENS:-10}
  [[ "$count" =~ ^[1-9][0-9]*$ ]] || fail "RUNE_OPENS must be a positive integer"
  say "sampling $count opens of $1"
  start=$(wc -l < "$log")
  for ((i = 0; i < count; ++i)); do
    mark
    send key t cmd
    await "$2" "$1 didn't open"
    send key escape
    sleep 0.1
  done
  tail -n +"$((start + 1))" "$log" | grep "$2" | awk '{print $(NF-1)}' > "$out/$1-ms.txt"
  [ "$(wc -l < "$out/$1-ms.txt")" -eq "$count" ] || fail "unexpected $1 sample count"
}

send resize 1150 740
open_page "$light_url"
light=$opened_tab
open_page "$dark_url"
dark=$opened_tab
state
if [ "$(field rail_mode)" = expanded ]; then send run Toggle Sidebar; fi
send theme dark
sleep 0.4
# ScreenCaptureKit can stall window attachment and key focus on the next few opens.
# Run both timing series before the first capture, retaining every sample.
opens GPUI '^browser: command bar first frame in'
idle_sample gpui
send rune on
sleep 0.4
opens Rune '^rune: field visible'
idle_sample rune
send rune off

capture base all
send rune on
rune_check "highlight $dark " "wrong initial selection"
capture rail all
send key t cmd
rune_check 'rail 1 field 1 key 1' "One Field didn't take focus"
send type light
rune_check 'text "light" marked None' "typing didn't reach Rune"
capture field all
mark
send key return
await "^browser: selected $light " "filtered tab didn't open"
await '^rune: frame rail .* next 0.0000 y ' "selection didn't animate"
await '^rune: frame rail .* next -1.0000 y ' "selection never settled"
rune_check "highlight $light " "selection didn't follow the tab"
state
expect_state selected "$light" "GPUI and Rune disagree"
send key f cmd
send type fox
mark
send key return
await "^browser: find $light open 1 of 72 fox" "Find didn't reach Chromium"
capture find all
send key escape
rune_check 'rail 1 field 0' "Escape didn't dismiss Find"
send key t cmd
send ime on
send type nihon
send key space
rune_check 'text "" marked Some("日本語")' "no Japanese preedit"
send key return
rune_check 'text "日本語" marked None' "Return didn't commit the composition"
send ime off
capture ime all
send key escape
rune_check 'rail 1 field 0' "Escape didn't dismiss One Field"
grep -q "^browser: drive $step done, .*focus RenderWidgetHostViewCocoa" "$log" ||
  fail "Escape didn't return focus to the page"
mark
send click 150 194
await "^browser: selected $dark " "clicking the tab didn't select it"
rune_check "highlight $dark " "rail didn't follow the click"
send key t cmd
send resize 930 660
capture resized all
send key escape
send rune off
send theme light
sleep 0.4
send rune on
send click 150 124
rune_check 'rail 1 field 1 key 1' "New Tab didn't open One Field"
capture light all
send click 680 400
rune_check 'rail 1 field 0' "clicking the page didn't close One Field"
send key t cmd
send type "http://light.localhost:$port/occupied"
mark
send key return
await "^browser: loaded [0-9]* http://light.localhost:$port/occupied" "address didn't load"
send rune off
send key t cmd
state
expect_state key_window modal "GPUI didn't recover its shortcut"
send key escape
say "Rune passed, captures and samples in $out"
